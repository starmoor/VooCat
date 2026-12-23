//! 多跳平台路由：基于固定容量 Dijkstra 在当前地形图上规划最多 `MAX_JUMP_HOPS` 跳的连续跳跃路径。

use super::*;

/// 单次连续多跳规划允许的最大跳数。
pub const MAX_JUMP_HOPS: usize = 4;

/// 一条非空的连续跳跃路线（由 1 到 `MAX_JUMP_HOPS` 个合法单跳依次组成）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpRoute {
    hops: Vec<JumpCandidate>,
}

impl JumpRoute {
    /// 构造非空跳跃路线；传入空切片/空列表时返回 `None`。
    pub fn new(hops: Vec<JumpCandidate>) -> Option<Self> {
        (!hops.is_empty()).then_some(Self { hops })
    }

    /// 按顺序返回各跳只读切片。
    pub fn hops(&self) -> &[JumpCandidate] {
        &self.hops
    }

    /// 路线首跳（由构造不变量保证非空）。
    pub fn first(&self) -> JumpCandidate {
        self.hops[0]
    }

    /// 路线终跳（对应最终落脚平台，由构造不变量保证非空）。
    pub fn last(&self) -> JumpCandidate {
        self.hops.last().copied().unwrap_or(self.hops[0])
    }

    /// 路线包含的跳数。
    pub fn len(&self) -> usize {
        self.hops.len()
    }

    /// 是否为空路线（恒为 `false`，仅用于满足 `len`/`is_empty` 成对约定）。
    pub fn is_empty(&self) -> bool {
        self.hops.is_empty()
    }
}

/// 带总水平行程（助跑 + 飞行，物理像素）的规划结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedJumpRoute {
    pub route: JumpRoute,
    pub total_dist: i64,
}

/// 跳跃候选重映射与多跳路由查询上下文。
#[derive(Debug, Clone, Copy)]
pub struct RouteQuery<'a> {
    pub terrain: &'a TerrainMap,
    pub windows: &'a [WindowInfo],
    pub cur: Platform,
    pub cur_foot_x: i32,
    pub now: MonoMs,
    pub require_stable: bool,
    pub env: JumpEnvelope,
}

impl RouteQuery<'_> {
    /// 以新的起点平台与脚底横坐标派生子查询，其余环境条件不变。
    pub fn at(self, cur: Platform, cur_foot_x: i32) -> Self {
        Self {
            cur,
            cur_foot_x,
            ..self
        }
    }
}

/// 枚举从 `q.cur` 出发、经窗口障碍重映射与抛物线校验后的合法 1-hop 候选（按目标段去重）。
pub fn reachable_remapped_jumps(q: RouteQuery<'_>, prefer_x: Option<i32>) -> Vec<JumpCandidate> {
    let s = q.terrain.scale();
    let area_top = q.terrain.area().y;
    let mut out: Vec<JumpCandidate> = Vec::new();
    for raw in q.terrain.reachable_jumps_with_envelope(
        &q.cur,
        q.cur_foot_x,
        q.now,
        q.require_stable,
        prefer_x,
        q.env,
    ) {
        let Some(c) = remap_jump_candidate_with_obstacles(q, raw, prefer_x) else {
            continue;
        };
        if out
            .iter()
            .any(|e| e.target == c.target && e.target_seg == c.target_seg)
        {
            continue;
        }
        if solve_parabola(
            Point::new(c.takeoff_x, q.cur.y),
            Point::new(c.land_x, c.land_y),
            area_top,
            s,
        )
        .is_some()
        {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Copy)]
struct RouteNode {
    hops: usize,
    dist: i64,
    prev: usize,
    leg: JumpCandidate,
}

/// 计算从 `q.cur` 到当前地形中所有可达平台段的最优连续跳跃路线（按 `(跳数, 总水平距离, 平台序号)` 升序）。
/// 若指定 `prefer_target` 与 `prefer_x`，仅对进入 `prefer_target` 的那一跳应用 `prefer_x` 落点偏好。
pub fn plan_jump_routes(
    q: RouteQuery<'_>,
    prefer_target: Option<SurfaceId>,
    prefer_x: Option<i32>,
) -> Vec<PlannedJumpRoute> {
    plan_jump_routes_with_max_hops(q, prefer_target, prefer_x, MAX_JUMP_HOPS)
}

/// 计算从 `q.cur` 到所有可达平台段的最优连续跳跃路线，并按 `max_hops.max(1)` 限制最大跳数。
pub fn plan_jump_routes_with_max_hops(
    q: RouteQuery<'_>,
    prefer_target: Option<SurfaceId>,
    prefer_x: Option<i32>,
    max_hops: usize,
) -> Vec<PlannedJumpRoute> {
    let hop_cap = max_hops.max(1);
    let platforms = q.terrain.platforms();
    let n = platforms.len().min(MAX_PLATFORMS);
    let Some(start) = platforms[..n]
        .iter()
        .position(|p| p.id == q.cur.id && p.seg == q.cur.seg)
    else {
        return Vec::new();
    };

    let mut visited = [false; MAX_PLATFORMS];
    let mut keys: [Option<(usize, i64)>; MAX_PLATFORMS] = [None; MAX_PLATFORMS];
    let mut nodes: [Option<RouteNode>; MAX_PLATFORMS] = [None; MAX_PLATFORMS];
    keys[start] = Some((0, 0));

    for _ in 0..n {
        let mut pick: Option<(usize, (usize, i64))> = None;
        for i in 0..n {
            if visited[i] {
                continue;
            }
            if let Some(k) = keys[i]
                && pick.is_none_or(|(_, bk)| k < bk)
            {
                pick = Some((i, k));
            }
        }
        let Some((u, (hops, dist))) = pick else {
            break;
        };
        visited[u] = true;
        if hops >= hop_cap {
            continue;
        }
        let from_x = if u == start {
            q.cur_foot_x
        } else {
            nodes[u].map_or(q.cur_foot_x, |nd| nd.leg.land_x)
        };
        let step_q = q.at(platforms[u], from_x);
        let mut edges = reachable_remapped_jumps(step_q, None);
        if let (Some(pt), Some(px)) = (prefer_target, prefer_x)
            && edges.iter().any(|c| c.target == pt)
        {
            let preferred: Vec<JumpCandidate> = reachable_remapped_jumps(step_q, Some(px))
                .into_iter()
                .filter(|c| c.target == pt)
                .collect();
            if !preferred.is_empty() {
                edges.retain(|c| {
                    c.target != pt || !preferred.iter().any(|p| p.target_seg == c.target_seg)
                });
                edges.extend(preferred);
            }
        }
        for leg in edges {
            let Some(v) = platforms[..n]
                .iter()
                .position(|p| p.id == leg.target && p.seg == leg.target_seg)
            else {
                continue;
            };
            if v == start || visited[v] {
                continue;
            }
            let walk_d = (i64::from(leg.takeoff_x) - i64::from(from_x)).abs();
            let fly_d = (i64::from(leg.land_x) - i64::from(leg.takeoff_x)).abs();
            let next_key = (hops + 1, dist.saturating_add(walk_d).saturating_add(fly_d));
            if keys[v].is_none_or(|cur_k| next_key < cur_k) {
                keys[v] = Some(next_key);
                nodes[v] = Some(RouteNode {
                    hops: next_key.0,
                    dist: next_key.1,
                    prev: u,
                    leg,
                });
            }
        }
    }

    let mut ranked: Vec<(usize, usize, i64)> = Vec::new();
    for (idx, node) in nodes[..n].iter().enumerate() {
        if let Some(nd) = node {
            ranked.push((nd.hops, idx, nd.dist));
        }
    }
    ranked.sort_by_key(|&(hops, idx, dist)| (hops, dist, idx));

    let mut out = Vec::with_capacity(ranked.len());
    for (hops, idx, total_dist) in ranked {
        let mut rev = Vec::with_capacity(hops);
        let mut cursor = idx;
        while cursor != start {
            let Some(nd) = nodes[cursor] else {
                rev.clear();
                break;
            };
            rev.push(nd.leg);
            cursor = nd.prev;
        }
        if !rev.is_empty() {
            rev.reverse();
            out.push(PlannedJumpRoute {
                route: JumpRoute { hops: rev },
                total_dist,
            });
        }
    }
    out
}

/// 规划从 `q.cur` 到指定目标 `SurfaceId` 的最优连续跳跃路线。
pub fn plan_jump_route_to(
    q: RouteQuery<'_>,
    target: SurfaceId,
    prefer_x: Option<i32>,
) -> Option<JumpRoute> {
    plan_jump_route_to_with_max_hops(q, target, prefer_x, MAX_JUMP_HOPS)
}

/// 规划从 `q.cur` 到指定目标 `SurfaceId` 的最优连续跳跃路线，并按 `max_hops.max(1)` 限制最大跳数。
pub fn plan_jump_route_to_with_max_hops(
    q: RouteQuery<'_>,
    target: SurfaceId,
    prefer_x: Option<i32>,
    max_hops: usize,
) -> Option<JumpRoute> {
    plan_jump_routes_with_max_hops(q, Some(target), prefer_x, max_hops)
        .into_iter()
        .filter(|pr| pr.route.last().target == target)
        .min_by_key(|pr| {
            let pref = prefer_x.map_or(0, |px| {
                (i64::from(pr.route.last().land_x) - i64::from(px)).abs()
            });
            (pr.route.len(), pref, pr.total_dist)
        })
        .map(|pr| pr.route)
}
