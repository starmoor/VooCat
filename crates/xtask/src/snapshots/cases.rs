//! 渲染视觉回归快照清单：覆盖基础站/坐/卧、R9e、R9f、头晕、气泡与探头裁剪等代表性帧。

/// 单条快照渲染用例定义。
#[derive(Debug, Clone, Copy)]
pub(super) struct SnapshotCase {
    /// 快照文件名（不含 `.png` 后缀）。
    pub name: &'static str,
    /// 传给 `voocat render` 的参数（不含 `--out` 与 `--scale`）。
    pub render_args: &'static [&'static str],
}

/// 默认快照矩阵（按 `--scale 1` 渲染，兼顾 192×192 细节辨识与仓库体积克制）。
pub(super) const CASES: &[SnapshotCase] = &[
    // 基础站 / 坐 / 睡（卧）
    SnapshotCase {
        name: "stand-idle",
        render_args: &["--pose", "idle"],
    },
    SnapshotCase {
        name: "sit",
        render_args: &["--pose", "sit"],
    },
    SnapshotCase {
        name: "lie",
        render_args: &["--pose", "lie"],
    },
    // R9e：洗脸舔毛 / 竖腿舔毛 / 歪头压扁 / 高拱背炸毛惊吓
    SnapshotCase {
        name: "groom-face",
        render_args: &["--pose", "groom", "--t", "0.50"],
    },
    SnapshotCase {
        name: "groom-hind",
        render_args: &["--pose", "groom-hind", "--t", "1.0"],
    },
    SnapshotCase {
        name: "squash-tilt",
        render_args: &["--pose", "squash"],
    },
    SnapshotCase {
        name: "panic",
        render_args: &["--pose", "panic"],
    },
    // R9f：敲键盘 / 踩奶软垫 / 退出三主题（小木门、猫窝、纸箱）
    SnapshotCase {
        name: "type-keyboard",
        render_args: &["--pose", "type", "--t", "0.45"],
    },
    SnapshotCase {
        name: "knead-blanket",
        render_args: &["--pose", "knead", "--t", "0.80"],
    },
    SnapshotCase {
        name: "depart-door",
        render_args: &["--pose", "depart", "--t", "0.65"],
    },
    SnapshotCase {
        name: "depart-bed",
        render_args: &["--pose", "depart-bed", "--t", "0.80"],
    },
    SnapshotCase {
        name: "depart-box",
        render_args: &["--pose", "depart-box", "--t", "0.55"],
    },
    // 头晕、气泡整窗与探头裁剪（隐藏与穿窗暗影）
    SnapshotCase {
        name: "dizzy",
        render_args: &["--pose", "dizzy", "--t", "0.95"],
    },
    SnapshotCase {
        name: "bubble-say",
        render_args: &["--pose", "sit", "--say", "喵~"],
    },
    SnapshotCase {
        name: "peek-clip-right",
        render_args: &["--peek-clip", "right"],
    },
    SnapshotCase {
        name: "peek-shadow-left",
        render_args: &["--peek-clip", "left:shadow"],
    },
    // ID-33：互动扩展道具（饭碗、水碗、毛线球、猫抓板）
    SnapshotCase {
        name: "prop-eat",
        render_args: &["--pose", "eat", "--t", "0.45"],
    },
    SnapshotCase {
        name: "prop-drink",
        render_args: &["--pose", "drink", "--t", "0.45"],
    },
    SnapshotCase {
        name: "prop-yarn",
        render_args: &["--pose", "yarn", "--t", "0.45"],
    },
    SnapshotCase {
        name: "prop-scratch",
        render_args: &["--pose", "scratch", "--t", "0.45"],
    },
    // ID-32：品种毛色图鉴、体型视觉缩放与年龄成长外观
    SnapshotCase {
        name: "breed-calico",
        render_args: &["--pose", "sit", "--breed", "calico"],
    },
    SnapshotCase {
        name: "breed-siamese",
        render_args: &["--pose", "idle", "--breed", "siamese"],
    },
    SnapshotCase {
        name: "age-kitten",
        render_args: &[
            "--pose",
            "idle",
            "--breed",
            "dragon_li",
            "--age-months",
            "3",
        ],
    },
    SnapshotCase {
        name: "body-chubby",
        render_args: &["--pose", "sit", "--breed", "orange_tabby", "--weight", "92"],
    },
    // ID-32 补齐剩余 5 个品种与老年猫银霜，及 ID-38 扑空腾空关键帧
    SnapshotCase {
        name: "breed-cow-cat",
        render_args: &["--pose", "idle", "--breed", "cow_cat"],
    },
    SnapshotCase {
        name: "breed-dragon-li",
        render_args: &["--pose", "sit", "--breed", "dragon_li"],
    },
    SnapshotCase {
        name: "breed-british-shorthair",
        render_args: &["--pose", "idle", "--breed", "british_shorthair"],
    },
    SnapshotCase {
        name: "breed-ragdoll",
        render_args: &["--pose", "sit", "--breed", "ragdoll"],
    },
    SnapshotCase {
        name: "breed-american-shorthair",
        render_args: &["--pose", "idle", "--breed", "american_shorthair"],
    },
    SnapshotCase {
        name: "age-senior",
        render_args: &[
            "--pose",
            "idle",
            "--breed",
            "orange_tabby",
            "--age-months",
            "180",
        ],
    },
    SnapshotCase {
        name: "pounce",
        render_args: &["--pose", "pounce", "--t", "0.45"],
    },
    // 决策 #12：三档发言气泡（需点击确认提醒气泡与可点击互动气泡）
    SnapshotCase {
        name: "bubble-ack",
        render_args: &[
            "--pose",
            "sit",
            "--say",
            "到点吃药啦，记得喝温水",
            "--bubble-kind",
            "ack",
        ],
    },
    SnapshotCase {
        name: "bubble-interactive",
        render_args: &[
            "--pose",
            "sit",
            "--say",
            "刚才去哪玩啦？点我聊聊",
            "--bubble-kind",
            "interactive",
        ],
    },
    // ID-40 / ID-39：高频动作第二姿态变体（前趴拜佛伸懒腰、揣手母鸡蹲、后仰卷舌大哈欠）
    SnapshotCase {
        name: "stretch-bow",
        render_args: &["--pose", "stretch-bow", "--t", "0.80"],
    },
    SnapshotCase {
        name: "sleep-loaf",
        render_args: &["--pose", "sleep-loaf", "--t", "0.80"],
    },
    SnapshotCase {
        name: "yawn-big",
        render_args: &["--pose", "yawn-big", "--t", "0.80"],
    },
    // ID-40 / ID-39：高频互动第二姿态变体（仰脸轻飞机耳蹭手、闭眼深踩奶、伏低翘臀盯鼠）
    SnapshotCase {
        name: "pet-nuzzle",
        render_args: &["--pose", "pet-nuzzle", "--t", "0.65"],
    },
    SnapshotCase {
        name: "knead-bliss",
        render_args: &["--pose", "knead-bliss", "--t", "0.60"],
    },
    SnapshotCase {
        name: "watch-crouch",
        render_args: &["--pose", "watch-crouch", "--t", "0.55"],
    },
    // ID-40 / ID-39：高频行为第二姿态变体（慢眨眼问号尾打招呼、犯困摸鱼敲键盘、拉长面条猫）
    SnapshotCase {
        name: "greet-blink",
        render_args: &["--pose", "greet-blink", "--t", "1.40"],
    },
    SnapshotCase {
        name: "type-sleepy",
        render_args: &["--pose", "type-sleepy", "--t", "1.60"],
    },
    SnapshotCase {
        name: "held-long",
        render_args: &["--pose", "held-long", "--t", "0.70"],
    },
    // R14：高拉伸「窜」动作与开箱第三幕（纸箱防裁切 + 鱼形铭牌刻字）
    SnapshotCase {
        name: "dart",
        render_args: &["--pose", "dart"],
    },
    SnapshotCase {
        name: "onboard-nameplate",
        render_args: &["--prop", "onboard-nameplate"],
    },
    // Batch 52 / R96：ID-45 钻纸箱躲猫猫三段演出与 ID-44 激光红点/扑击尘土特效原语
    SnapshotCase {
        name: "peek-box-hide",
        render_args: &["--pose", "peek-box", "--t", "0.35"],
    },
    SnapshotCase {
        name: "peek-box-swat",
        render_args: &["--pose", "peek-box-swat", "--t", "0.45"],
    },
    SnapshotCase {
        name: "peek-box-pop",
        render_args: &["--pose", "peek-box-pop", "--t", "0.35"],
    },
    SnapshotCase {
        name: "fx-laser-dust",
        render_args: &["--prop", "laser-dust", "--t", "0.35"],
    },
    // Batch 53 / R97：ID-46 小鱼干/猫条投喂演出与克制氛围情绪粒子
    SnapshotCase {
        name: "treat-fish",
        render_args: &["--pose", "treat-fish", "--t", "0.45"],
    },
    SnapshotCase {
        name: "treat-tube",
        render_args: &["--pose", "treat-tube", "--t", "0.45"],
    },
    SnapshotCase {
        name: "ambient-sleep-zzz",
        render_args: &["--prop", "ambient-sleep-zzz", "--t", "0.40"],
    },
    SnapshotCase {
        name: "ambient-happy-hearts",
        render_args: &["--prop", "ambient-happy-hearts", "--t", "0.40"],
    },
    // Batch 54 / R98：ID-46 深夜月牙/清晨微光氛围粒子与 ID-49 滚动毛线球动态视觉
    SnapshotCase {
        name: "ambient-night-moon",
        render_args: &["--prop", "ambient-night-moon", "--t", "0.40"],
    },
    SnapshotCase {
        name: "ambient-morning-glow",
        render_args: &["--prop", "ambient-morning-glow", "--t", "0.40"],
    },
    SnapshotCase {
        name: "yarn-roll",
        render_args: &["--prop", "yarn-roll", "--t", "0.45"],
    },
    // Batch 55 / R99：ID-49 高速弹跳毛线球与多猫贴贴打盹氛围视觉
    SnapshotCase {
        name: "yarn-roll-bounce",
        render_args: &["--prop", "yarn-roll-bounce", "--t", "0.35"],
    },
    SnapshotCase {
        name: "social-cuddle",
        render_args: &["--prop", "social-cuddle", "--t", "0.40"],
    },
    // Batch 56 / R100：ID-51 桌面微天气视觉层（斜雨涟漪、飘雪、旋落秋叶）
    SnapshotCase {
        name: "weather-rain",
        render_args: &["--prop", "weather-rain", "--t", "0.35"],
    },
    SnapshotCase {
        name: "weather-snow",
        render_args: &["--prop", "weather-snow", "--t", "0.35"],
    },
    SnapshotCase {
        name: "weather-leaves",
        render_args: &["--prop", "weather-leaves", "--t", "0.35"],
    },
    // Batch 57 / R101：ID-51 暖阳微天气与 ID-54 午后晒太阳光斑
    SnapshotCase {
        name: "weather-sunbeam",
        render_args: &["--prop", "weather-sunbeam", "--t", "0.35"],
    },
    SnapshotCase {
        name: "sunbath-glow",
        render_args: &["--prop", "sunbath-glow", "--t", "0.35"],
    },
    // Batch 58 / R102：ID-54 抓板木屑与 ID-59 踩踩肉垫印
    SnapshotCase {
        name: "scratch-sparks",
        render_args: &["--prop", "scratch-sparks", "--t", "0.35"],
    },
    SnapshotCase {
        name: "pawprints",
        render_args: &["--prop", "pawprints", "--t", "0.45"],
    },
    // Batch 59 / R103：ID-57 桌面暖绒猫窝（猫蜷睡包裹态与空窝等待态）
    SnapshotCase {
        name: "cozy-nest",
        render_args: &["--prop", "cozy-nest", "--t", "0.35"],
    },
    SnapshotCase {
        name: "cozy-nest-empty",
        render_args: &["--prop", "cozy-nest-empty", "--t", "0.0"],
    },
    // Batch 60 / R104：暖绒猫窝 + 午后暖阳多层实机合成基线
    SnapshotCase {
        name: "cozy-nest-sunbeam",
        render_args: &["--prop", "cozy-nest-sunbeam", "--t", "0.35"],
    },
    // Batch 61 / R105：ID-63 纯向量小配饰与季节头饰（酒红领结、暖冬围巾、耳侧星光发夹）
    SnapshotCase {
        name: "accessory-bowtie",
        render_args: &["--pose", "sit", "--accessory", "bowtie"],
    },
    SnapshotCase {
        name: "accessory-scarf",
        render_args: &["--pose", "sit", "--accessory", "scarf"],
    },
    SnapshotCase {
        name: "accessory-star-clip",
        render_args: &["--pose", "sit", "--accessory", "star-clip"],
    },
    // Batch 62 / R106：ID-63 夏日草帽与睡姿酒红领结视觉回归基线
    SnapshotCase {
        name: "accessory-straw-hat",
        render_args: &["--pose", "sit", "--accessory", "straw-hat"],
    },
    SnapshotCase {
        name: "accessory-bowtie-sleep",
        render_args: &[
            "--pose",
            "sleep-loaf",
            "--t",
            "0.80",
            "--accessory",
            "bowtie",
        ],
    },
    // Batch 63 / R107：ID-70 气泡微边框皮肤与 ID-72 深夜护眼月光柔化预览基线
    SnapshotCase {
        name: "bubble-warm-note",
        render_args: &["--prop", "bubble-warm-note"],
    },
    SnapshotCase {
        name: "bubble-starlight",
        render_args: &["--prop", "bubble-starlight"],
    },
    // Batch 64 / R108：ID-68 桌面小水碗舔水叠加层基线
    SnapshotCase {
        name: "water-bowl-lapping",
        render_args: &["--prop", "water-bowl-lapping", "--t", "0.35"],
    },
    // Batch 65 / R109：ID-74 气泡皮肤与深夜护眼月光柔化实机渲染直连基线
    SnapshotCase {
        name: "moonlight-tint",
        render_args: &["--prop", "moonlight-tint"],
    },
    // Batch 66 / R110：ID-76 呼吸引导柔和光环与 ID-80 番茄钟极简进度弧角标基线
    SnapshotCase {
        name: "breathing-inhale",
        render_args: &["--prop", "breathing-inhale", "--t", "0.65"],
    },
    SnapshotCase {
        name: "focus-ring",
        render_args: &["--prop", "focus-ring", "--t", "0.68"],
    },
    // Batch 67 / R111：ID-79 桌面绿植五阶段盛开态叠加层基线
    SnapshotCase {
        name: "desk-plant-blooming",
        render_args: &["--prop", "desk-plant-blooming", "--t", "0.35"],
    },
    // Batch 68 / R112：ID-82 今日陪伴高光贴纸卡（384×416 透明圆角留念卡）基线
    SnapshotCase {
        name: "highlight-card",
        render_args: &["--prop", "highlight-card"],
    },
];
