//! `voocat help` 输出的命令行帮助文本。

pub const USAGE: &str = "\
voocat - 会感知、有记忆、可扩展的桌面宠物

用法: voocat <命令> [选项]

命令:
  run                 跑一个宠物实例
  status              查询运行中的实例
  stop                让运行中的实例退出
  shot                让实例截一张自己周围的屏幕并存成 PNG
  frame               让实例把自己窗口合成后的样子存成 PNG
  dump-terrain        导出脱敏桌面地形快照，[--out <路径|->] [--id 实例] | --from-file <fixture.json|-> --svg <out.svg|->
  sim-cursor          测试用：注入光标位置，--x --y [--secs]
  sim-drag            测试用：模拟一次左键拖动，--dx --dy [--hold-ms 毫秒]
  sim-micro <id>      测试用：强制触发单个微动作，[--variant N] [--id 实例]
  sim-release         测试用：撤销光标注入并立刻松开悬空拖动
  sim-say             测试用：让猫说一句话，--text [--ms] [--kind passive|interactive|ack]
  say <text>          让猫说一句话，[--kind passive|interactive|ack] [--ms 毫秒] [--id 实例]
  sim-action          测试用：喂食喝水玩耍摸头，--what eat|drink|play|snack|pet
  sim-focus           测试用：注入前台窗口，--exe --title [--secs 600]
  sim-idle            测试用：注入空闲时长，--ms [--secs]
  sim-session         测试用：注入锁屏等事件，--what lock|unlock|connect|disconnect|suspend|resume|boot [--ago-ms 毫秒]
  sim-clock           测试用：把时区偏移整个换成 --offset-secs 秒，28800 是北京时间 [--secs 600]
  sim-password        测试用：注入密码框焦点信号，on|off [--id 实例]
  sim-laser           测试用：开关或查询激光红点逗猫模式，on|off|status [--id 实例]
  sim-peek-box        测试用：控制或查询钻纸箱躲猫猫，start|swat|pop|stop|status [--id 实例]
  sim-treat           测试用：投喂小鱼干/猫条或查询投喂状态，fish|tube|status [--id 实例]
  sim-yarn            测试用：控制或查询可拨动毛线球，spawn|flick|stop|status [--vx 速度] [--id 实例]
  sim-weather         测试用：切换或查询桌面微天气，clear|sunbeam|rain|snow|leaves|status [--id 实例]
  sim-env             测试用：控制或查询晒太阳与猫抓板解压，sunbath|scratch|stop|status [--id 实例]
  sim-nest            测试用：控制或查询桌面猫窝小基地，place|remove|nap|status [--x N] [--id 实例]
  sim-pawprints       测试用：触发踩踩肉垫印轻互动动画，[--id 实例]
  sim-skit            测试用：触发或查询多猫同屏互动小剧场，blink|yarn|nuzzle|status [--id 实例]
  sim-timer           测试用：控制或查询快捷喝水歇眼倒计时，start <分钟> [--label 文案] | cancel | status [--id 实例]
  sim-pedometer       测试用：查询今日猫步计步器与窗顶跳跃里程碑，[--id 实例]
  sim-drink           测试用：触发桌面小水碗一起喝水打卡，[--id 实例]
  sim-todo-clear      测试用：触发今日便签全清庆贺联动，[--id 实例]
  sim-reset-props     测试用：一键复位猫窝与小水碗桌面锚点，[--id 实例]
  sim-breathe         测试用：开关或切换桌面专注呼吸引导（4-4-4-4），[--on|--off] [--id 实例]
  sim-plant           测试用：控制桌面小花盆（摆出/收起/浇水），[--on|--off|--water] [--id 实例]
  sim-milestone       测试用：查询或预览专注里程碑彩蛋，[--tier focus|hydration|todo|pedometer|plant] [--id 实例]
  sim-engagement      测试用：只读查询心情×性格互动画像快照与原地演出位移锁，[--id 实例]
  sim-windows         测试用：注入可见窗口列表（Z 序从前到后）或清除，--windows JSON数组 | --file <路径|-> | --clear [--id 实例]
  sim-jump            测试用：无视 1200ms 稳定门控发起多跳连续跳跃（默认最多 4 跳，调试面板可调至 6 跳），[--target 窗口ID，0表地面] [--id 实例]
  sim-onboard         测试用：启动或跳转开箱幕次，[--act package|flee|calm|nameplate|call|settle] [--replay]
  sim-text            测试用：向第三幕铭牌注入输入，[--text 字] [--confirm] [--focus] [--skip]
  sim-call            测试用：向第四幕呼叫喵星注入提交，[--planet deepseek|glm|custom] [--key 密钥] [--base-url 地址] [--model 模型] [--keep] [--skip]
  sim-tool            测试用：调一个工具，走大模型调用的同一条路，--name 名 [--args JSON]，--id 选实例
  mod init <id>       生成最小 mod 脚手架目录，[--template lua|pools|sprites]（默认 lua）[--out 目录] [--name 名] [--author 作者] [--force]
  mod schema          输出或导出 mod.toml JSON Schema（Draft 2020-12），[--out 路径]
  mod list            列出实例装了的 mod，没装上的附原因，--id 选实例
  mod reload          让实例重读 mods 目录，--id 选实例
  mod check <目录>    不起实例，把一个 mod 目录装一遍，报出它登记的工具、钩子与定时器；[--smoke] 在隔离沙箱跑离线冒烟
  mod import <zip>    装一个 mod 包，--force 换掉同 id 的旧版，装完让运行中的实例重载
  mod export <id>     把装着的 mod 打成 zip，--out 给路径，不给是当前目录下的 <id>.zip；已经有了要 --force 才盖
  mod disable <id>    停用一个 mod，内置的也行；实例在跑的话顺手重载
  mod enable <id>     恢复一个停用着的 mod
  mod remove <id>     卸载一个外部 mod 并清理状态记录（不能卸载内置 mod）；实例在跑的话顺手重载
                      import、disable、enable、remove 跟 list、reload 一样，实例用 --id 选，默认 cat-1
  usage               读某一天（或最近多天）的使用记录汇总，[--day/--date YYYY-MM-DD] [--summary [--days 1..31] [--llm] | --tokens]，默认今天
  llm ping            探活：读大模型配置，发一句最短的话
  chat                跟猫说一句话，--text 话；回答出现在猫的气泡与日志里
  reminder list       列出手动定时提醒
  reminder add        加一条：--text 话 (--every 45m [--from 9:00 --to 18:00] | --daily 09:30 [--weekdays 星期] | --in 15m | --once 时间)
  reminder remove     删一条：--id 提醒编号，形如 r123
  reminder enable     启用一条：--id 提醒编号
  reminder disable    停用一条：--id 提醒编号
  reminder prune      清理已完成单次提醒，[--all-done] 清理全部已完成
                      变更后通知实例重读提醒，实例用 --instance 选，默认 cat-1
  settings show       查看当前音量、漫步频率、窗顶地形、免打扰、眼神模式、开机自启与大模型配置
  settings set        修改设置：--volume 0..100 --muted on|off --wander off|rare|normal --window-terrain on|off --dnd on|off --gaze-mode action|cursor --autostart on|off --llm-enabled on|off --provider deepseek|glm|custom --model 名 --base-url 地址 --api-key 密钥 [--id 实例]
  instance list       列出已知与运行中的宠物实例
  instance start      拉起新实例，不给 --id 时自动分配下一个 cat-N
  instance stop       停止指定实例：--id 实例名
  pomodoro start      开启番茄钟，默认 25/5；可选 --preset 25/5|50/10 或 --focus 分钟 --break 分钟 [--id 实例]
  pomodoro pause      暂停当前番茄钟 [--id 实例]
  pomodoro resume     恢复已暂停的番茄钟 [--id 实例]
  pomodoro skip       跳过当前专注或休息阶段 [--id 实例]
  pomodoro stop       停止当前番茄钟 [--id 实例]
  pomodoro status     查看当前番茄钟状态 [--id 实例]
  replay <file|->     离线确定性回放脱敏 NDJSON 事件流，[--steps N] [--no-check] | --sample <out.ndjson>
  render              headless 把猫画成 PNG，用来验渲染；--pose 姿态名 [--frames 1..12] [--t 秒] [--breed 品种] [--age-months 月龄] [--weight 肥胖值]；
                      --say 文字 [--bubble-kind passive|interactive|ack] 画带气泡整窗；--peek-clip left|right[:hide|shadow] 或 --occluder x,y,w,h[:hide|shadow]；
                      --prop package|tag|waves 画开箱道具，--name 铭牌上刻的字
  doctor              导出只读脱敏排障快照，[--id 实例] [--out <路径|->]
  selftest            headless 自检，不建窗口
  bench               headless 24 小时模拟稳定性压测与单帧渲染耗时剖析，--hours --frames --scale
  version             打印版本
  help                显示本帮助

run 选项:
  --id <name>         实例 id，默认 cat-1，只允许小写字母、数字与连字符
  --scale <float>     缩放，默认跟显示器 DPI
  --x <int> --y <int> 初始位置，默认主屏右下角
  --duration <secs>   跑够这么多秒自动退出，测试用
  --headless          不建窗口，只跑内核与渲染

通用选项:
  --json              机器可读输出，stdout 只有一行 JSON
";
