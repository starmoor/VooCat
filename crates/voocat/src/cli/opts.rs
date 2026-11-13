//! 轻量命令行选项解析器：支持 `--key value` 与 `--flag`，不依赖外部参数解析库。

/// 缩放上限。逻辑画布 192，16 倍是 3072 像素，再大单帧就上百 MB。
pub const MAX_SCALE: f32 = 16.0;

/// 解析后的命令行选项。`--key value` 是带值的，`--flag` 是开关，不认识的选项直接报用法错误。
pub struct Opts {
    values: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Opts {
    /// `options` 是带值的选项名，`flags` 是开关。带值选项后面必须紧跟一个不以 `--` 开头的值。
    pub fn parse(args: &[&str], options: &[&str], flags: &[&str]) -> Result<Opts, String> {
        debug_assert!(
            !options.contains(&"json") && !flags.contains(&"json"),
            "全局 --json 标志在 dispatch 阶段已剥离，子命令不得声明同名选项"
        );
        let mut values = Vec::new();
        let mut switches = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let arg = args[i];
            let Some(name) = arg.strip_prefix("--") else {
                return Err(format!("多余的位置参数 {arg}"));
            };
            if flags.contains(&name) {
                switches.push(name.to_string());
                i += 1;
                continue;
            }
            if !options.contains(&name) {
                let list: Vec<String> = options
                    .iter()
                    .chain(flags)
                    .map(|a| format!("--{a}"))
                    .collect();
                return Err(format!("未知选项 {arg}，可用：{}", list.join(" ")));
            }
            // 负数不算选项，可以是值。缺值就报错，不悄悄退回默认值。
            let value = args
                .get(i + 1)
                .copied()
                .filter(|n| !n.starts_with("--"))
                .ok_or_else(|| format!("--{name} 后面缺值"))?;
            values.push((name.to_string(), value.to_string()));
            i += 2;
        }
        Ok(Opts {
            values,
            flags: switches,
        })
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    /// 带值的数值选项，解析不了就报用法错误。
    pub fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(raw) => raw
                .parse::<T>()
                .map(Some)
                .map_err(|_| format!("--{name} 的值不对：{raw}")),
        }
    }

    /// `--scale`：必须是正的有限数，且不超过 `MAX_SCALE`。NaN 或 0 会让头部位置算成 0。
    pub fn scale(&self) -> Result<Option<f32>, String> {
        match self.number::<f32>("scale")? {
            Some(s) if s.is_finite() && s > 0.0 && s <= MAX_SCALE => Ok(Some(s)),
            Some(_) => Err(format!(
                "--scale 要大于 0 且不超过 {MAX_SCALE}：{}",
                self.get("scale").unwrap_or("?")
            )),
            None => Ok(None),
        }
    }
}
