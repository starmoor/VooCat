//! 多 mod 拓扑与优先级编排：处理冲突隔离、`load_after` 拓扑排序、优先级稳定决胜与环路安全兜底。

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

/// 参与加载排序的单个 mod 候选元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderCandidate {
    pub id: String,
    pub priority: i32,
    pub load_after: Vec<String>,
    pub conflicts: Vec<String>,
    /// 是否随程序内置；同优先级下盘上 mod 排在内置 mod 之前，保持 v1 语义兼容。
    pub bundled: bool,
    /// 原始发现顺序，用于同优先级内置 mod 的稳定决胜。
    pub discovery_index: usize,
}

/// 编排过程中产生的冲突跳过或环路告警条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderIssue {
    pub id: String,
    pub message: String,
}

/// 确定性编排结果：最终加载顺序、被冲突隔离的 mod 与非致命告警。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OrderPlan {
    pub ordered: Vec<String>,
    pub skipped: Vec<OrderIssue>,
    pub warnings: Vec<OrderIssue>,
}

/// 比较优先级与稳定决胜键：
/// 1. `priority` 降序（越大越靠前）；
/// 2. 非内置（盘上）优先于内置；
/// 3. 盘上 mod 按 `id` 字典序升序，内置 mod 保持发现顺序；
/// 4. 最后按 `discovery_index` 兜底，保证全平台严格确定。
fn rank_key(c: &OrderCandidate) -> (Reverse<i32>, bool, &str, usize) {
    let tie_id = if c.bundled { "" } else { c.id.as_str() };
    (Reverse(c.priority), c.bundled, tie_id, c.discovery_index)
}

/// 根据优先级、冲突声明与 `load_after` 依赖提示计算确定性加载顺序。
///
/// 规则：
/// - 双向冲突检测：若任一方在 `conflicts` 中声明对方，按 `rank_key` 靠前者胜出，后置项被隔离跳过并附清晰中文原因；
/// - 拓扑排序：遵守 `load_after`，未安装或已跳过的目标宽容忽略；
/// - 同层就绪节点按 `rank_key` 选取（优先级降序，同级按 `id` 字典序升序）；
/// - 若存在 `load_after` 环路，记录告警并按 `rank_key` 安全兜底输出，绝不死循环。
pub fn resolve_load_order(candidates: &[OrderCandidate]) -> OrderPlan {
    if candidates.is_empty() {
        return OrderPlan::default();
    }

    let mut by_rank: Vec<usize> = (0..candidates.len()).collect();
    by_rank.sort_by(|&a, &b| rank_key(&candidates[a]).cmp(&rank_key(&candidates[b])));

    let mut accepted: Vec<usize> = Vec::with_capacity(candidates.len());
    let mut skipped: Vec<OrderIssue> = Vec::new();

    for idx in by_rank {
        let cand = &candidates[idx];
        let winner = accepted.iter().copied().find(|&prev_idx| {
            let prev = &candidates[prev_idx];
            prev.conflicts.iter().any(|c| c == &cand.id)
                || cand.conflicts.iter().any(|c| c == &prev.id)
        });
        if let Some(prev_idx) = winner {
            skipped.push(OrderIssue {
                id: cand.id.clone(),
                message: format!("与已启用的 mod {} 冲突，已跳过", candidates[prev_idx].id),
            });
        } else {
            accepted.push(idx);
        }
    }

    let n = accepted.len();
    let id_to_local: HashMap<&str, usize> = accepted
        .iter()
        .enumerate()
        .map(|(local, &orig)| (candidates[orig].id.as_str(), local))
        .collect();

    let mut in_degree = vec![0usize; n];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (local, &orig) in accepted.iter().enumerate() {
        for dep in &candidates[orig].load_after {
            if let Some(&dep_local) = id_to_local.get(dep.as_str())
                && dep_local != local
            {
                dependents[dep_local].push(local);
                in_degree[local] += 1;
            }
        }
    }

    // 用 BTreeMap 做确定性优先队列（按 rank_key 升序即最优优先）。
    let mut ready: BTreeMap<(Reverse<i32>, bool, &str, usize), usize> = BTreeMap::new();
    for (local, &orig) in accepted.iter().enumerate() {
        if in_degree[local] == 0 {
            ready.insert(rank_key(&candidates[orig]), local);
        }
    }

    let mut ordered = Vec::with_capacity(n);
    let mut visited = vec![false; n];
    while let Some((_, local)) = ready.pop_first() {
        visited[local] = true;
        ordered.push(candidates[accepted[local]].id.clone());
        for &next in &dependents[local] {
            in_degree[next] -= 1;
            if in_degree[next] == 0 {
                ready.insert(rank_key(&candidates[accepted[next]]), next);
            }
        }
    }

    let mut warnings = Vec::new();
    if ordered.len() < n {
        let mut remaining: Vec<usize> = (0..n).filter(|&i| !visited[i]).collect();
        remaining.sort_by(|&a, &b| {
            rank_key(&candidates[accepted[a]]).cmp(&rank_key(&candidates[accepted[b]]))
        });
        let cycle_ids: Vec<&str> = remaining
            .iter()
            .map(|&local| candidates[accepted[local]].id.as_str())
            .collect();
        let cycle_text = cycle_ids.join("、");
        for &local in &remaining {
            let id = candidates[accepted[local]].id.clone();
            warnings.push(OrderIssue {
                id: id.clone(),
                message: format!(
                    "检测到 load_after 依赖环路（{cycle_text}），已按优先级与字母序安全兜底加载"
                ),
            });
            ordered.push(id);
        }
    }

    OrderPlan {
        ordered,
        skipped,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(id: &str, priority: i32, load_after: &[&str], conflicts: &[&str]) -> OrderCandidate {
        OrderCandidate {
            id: id.to_string(),
            priority,
            load_after: load_after.iter().map(|s| (*s).to_string()).collect(),
            conflicts: conflicts.iter().map(|s| (*s).to_string()).collect(),
            bundled: false,
            discovery_index: 0,
        }
    }

    #[test]
    fn pure_v1_defaults_degrade_to_alphabetical_order() {
        let list = vec![
            cand("zeta", 0, &[], &[]),
            cand("alpha", 0, &[], &[]),
            cand("mid", 0, &[], &[]),
        ];
        let plan = resolve_load_order(&list);
        assert_eq!(plan.ordered, vec!["alpha", "mid", "zeta"]);
        assert!(plan.skipped.is_empty());
        assert!(plan.warnings.is_empty());
    }

    #[test]
    fn priority_orders_higher_first_with_id_tiebreak() {
        let list = vec![
            cand("beta", 10, &[], &[]),
            cand("alpha", 10, &[], &[]),
            cand("low", -5, &[], &[]),
            cand("top", 50, &[], &[]),
        ];
        let plan = resolve_load_order(&list);
        assert_eq!(plan.ordered, vec!["top", "alpha", "beta", "low"]);
    }

    #[test]
    fn load_after_enforces_topology_and_ignores_missing_deps() {
        let list = vec![
            // 即使 priority 很高，也必须等 base 先加载；ghost 未安装应宽容忽略。
            cand("addon", 100, &["base", "ghost"], &[]),
            cand("base", 0, &[], &[]),
            cand("mid", 50, &[], &[]),
        ];
        let plan = resolve_load_order(&list);
        // 就绪层先有 mid(50) 和 base(0)，mid 先出，再出 base，解锁 addon(100)。
        assert_eq!(plan.ordered, vec!["mid", "base", "addon"]);
        assert!(plan.warnings.is_empty());
    }

    #[test]
    fn bidirectional_conflicts_isolate_lower_priority_mod() {
        let list = vec![
            cand("alpha", 10, &[], &[]),
            cand("beta", 5, &[], &["alpha"]),
            cand("gamma", 20, &[], &["delta"]),
            cand("delta", 15, &[], &[]),
        ];
        let plan = resolve_load_order(&list);
        assert_eq!(plan.ordered, vec!["gamma", "alpha"]);
        let skipped_ids: Vec<&str> = plan.skipped.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(skipped_ids, vec!["delta", "beta"]);
        assert!(plan.skipped[0].message.contains("gamma"));
        assert!(plan.skipped[1].message.contains("alpha"));
    }

    #[test]
    fn dependency_cycle_warns_and_falls_back_safely() {
        let list = vec![
            cand("mod-a", 10, &["mod-b"], &[]),
            cand("mod-b", 20, &["mod-a"], &[]),
            cand("clean", 0, &[], &[]),
        ];
        let plan = resolve_load_order(&list);
        assert_eq!(plan.ordered, vec!["clean", "mod-b", "mod-a"]);
        assert_eq!(plan.warnings.len(), 2);
        assert!(plan.warnings[0].message.contains("环路"));
    }
}
