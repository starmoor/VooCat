//! 开箱道具的画法：包裹、铭牌、罐头电话、信号波纹。
//! 坐标是猫那块 192×192 的逻辑画布，
//! 地面线与猫的脚底齐平。参数全由开箱的状态机给，这里只管画，越界的参数就地收拢，
//! 落点也一样：不是有限数的落位回到原点，否则整帧悄悄画空。

use std::f32::consts::TAU;

use tiny_skia::{Color, Path, PathBuilder, Transform};

use crate::{
    canvas::{self, Canvas},
    cat::{LINE, Look, rgb, rgba},
    text::{self, Font},
};

/// 猫的脚底线，与 `cat` 的地面线一致。
const GROUND: f32 = 150.0;

/// 不是有限数的参数换回默认值。路径沾上一个 NaN 就拼不出来，整帧是空的。
fn finite(value: f32, default: f32) -> f32 {
    if value.is_finite() { value } else { default }
}

/// 收进 0 到 1。
fn unit01(value: f32) -> f32 {
    finite(value, 0.0).clamp(0.0, 1.0)
}

/// 从一点到另一点的直线。
fn line(from: (f32, f32), to: (f32, f32)) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(from.0, from.1);
    pb.line_to(to.0, to.1);
    pb.finish()
}

fn circle(at: (f32, f32), radius: f32) -> Option<Path> {
    PathBuilder::from_circle(at.0, at.1, radius)
}

/// 两种颜色按 `k` 掺，不透明。两边都是合法颜色，掺出来的一定合法，兜底只是不让类型上多一层。
fn mix(a: Color, b: Color, k: f32) -> Color {
    let lerp = |x: f32, y: f32| x + (y - x) * k;
    Color::from_rgba(
        lerp(a.red(), b.red()),
        lerp(a.green(), b.green()),
        lerp(a.blue(), b.blue()),
        1.0,
    )
    .unwrap_or(a)
}

/// 同一个颜色换一个透明度。
fn faded(color: Color, alpha: u8) -> Color {
    Color::from_rgba(
        color.red(),
        color.green(),
        color.blue(),
        f32::from(alpha) / 255.0,
    )
    .unwrap_or(Color::TRANSPARENT)
}

/// 先用描边色描一圈粗的，再用本色盖一层细的，一根有轮廓的线。绳与尾巴用。
fn cord(cv: &mut Canvas, path: &Path, color: Color, look: &Look, width: f32, t: Transform) {
    cv.stroke(path, look.outline, width + LINE, t);
    cv.stroke(path, color, width, t);
}

/// 包裹此刻的样子。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Package {
    /// 离地高度，逻辑像素。落下时从大往小变，落地后是 0。
    pub lift: f32,
    /// 落地一瞬的压扁，1 是原样。
    pub squash: f32,
    /// 左右晃动的角度，度。
    pub tilt: f32,
    /// 盖子打开的程度，0 关着，1 全开。
    pub open: f32,
    /// 落地扬起的灰的浓度，0 没有，1 最浓。
    pub dust: f32,
}

impl Default for Package {
    fn default() -> Self {
        Package {
            lift: 0.0,
            squash: 1.0,
            tilt: 0.0,
            open: 0.0,
            dust: 0.0,
        }
    }
}

impl Package {
    fn tidied(self) -> Package {
        Package {
            lift: finite(self.lift, 0.0).clamp(0.0, 240.0),
            squash: finite(self.squash, 1.0).clamp(0.6, 1.3),
            tilt: finite(self.tilt, 0.0).clamp(-20.0, 20.0),
            open: unit01(self.open),
            dust: unit01(self.dust),
        }
    }
}

/// 箱子正面。
const BOX_L: f32 = 30.0;
const BOX_R: f32 = 162.0;
const BOX_T: f32 = 72.0;
/// 两片翻板合拢时占的位置，下沿压过箱口一点。
const FLAP_T: f32 = 50.0;
const FLAP_B: f32 = 78.0;
const CX: f32 = (BOX_L + BOX_R) / 2.0;
/// 盖子全开时转过的角度。快竖直、略往外斜一点，像两只竖起的耳朵。
const FLAP_OPEN_DEG: f32 = 88.0;

/// 把包裹画到画布的 `origin` 处，箱底落在地面线上。`label` 给了字体就在标签上写几个字。
pub fn draw_package(
    cv: &mut Canvas,
    look: &Look,
    package: Package,
    label: Option<(&Font, &str)>,
    origin: (f32, f32),
) -> Option<()> {
    let p = package.tidied();
    let origin = (finite(origin.0, 0.0), finite(origin.1, 0.0));
    // 与猫同理：绕支点的动作先在箱子自己的坐标系里算完，最后才平移到落点。
    // 压扁绕箱底的中心，抬起之后再晃，晃的支点跟着箱底走。
    let place = |local: Transform| {
        local
            .post_concat(canvas::squash_about((CX, GROUND), p.squash))
            .post_translate(0.0, -p.lift)
            .post_concat(canvas::rotate_about((CX, GROUND - p.lift), p.tilt))
            .post_translate(origin.0, origin.1)
    };
    let whole = place(Transform::identity());
    let kraft = rgb(0xE6_AB_6B);
    let kraft_shade = rgb(0xD5_95_54);
    let kraft_light = rgb(0xF4_C5_88);
    let twine = rgb(0xCE_5B_4E);

    draw_dust(cv, whole, p.dust)?;

    // 摇晃震动动感弧线（开箱前晃动得越厉害越明显）
    if p.tilt.abs() > 2.5 {
        let a = ((p.tilt.abs() / 14.0).clamp(0.25, 1.0) * 185.0) as u8;
        let mut shakes = PathBuilder::new();
        for side in [-1.0f32, 1.0] {
            let x = CX + side * 74.0;
            shakes.move_to(x, 86.0);
            shakes.quad_to(x + side * 7.0, 106.0, x, 126.0);
        }
        if let Some(shakes) = shakes.finish() {
            cv.stroke(&shakes, rgba(0x5B_3F_2B, a), 2.2, whole);
        }
    }

    // 开盖瞬间从箱口迸发冲出射线
    if p.open > 0.25 {
        let burst = ((p.open - 0.25) / 0.75).clamp(0.0, 1.0);
        let a = ((1.0 - burst * 0.45) * 190.0) as u8;
        let mut rays = PathBuilder::new();
        for (dx, dy, len) in [
            (-24.0, -18.0, 14.0),
            (0.0, -24.0, 16.0),
            (24.0, -18.0, 14.0),
        ] {
            let sx = CX + dx;
            let sy = BOX_T + dy * (0.4 + 0.6 * burst);
            rays.move_to(sx, sy);
            rays.line_to(sx + dx * 0.35, sy - len * burst);
        }
        if let Some(rays) = rays.finish() {
            cv.stroke(&rays, rgba(0xF5_B8_41, a), 2.4, whole);
        }
    }

    // 箱口里面是暗的，翻板一开才看得到，所以先画，被正面和翻板盖住。
    let mouth = canvas::rounded_rect(BOX_L + 5.0, BOX_T - 9.0, BOX_R - 5.0, BOX_T + 10.0, 4.0)?;
    cv.outlined(&mouth, rgb(0x4F_35_23), look.outline, LINE, whole);
    let front = canvas::rounded_rect(BOX_L, BOX_T, BOX_R, GROUND, 5.0)?;
    cv.outlined(&front, kraft, look.outline, LINE, whole);
    // 底部与右侧瓦楞纸立体阴影条，告别扁平色块
    if let Some(bottom_shade) =
        canvas::rounded_rect(BOX_L + 2.0, GROUND - 11.0, BOX_R - 2.0, GROUND - 1.5, 3.0)
    {
        cv.fill(&bottom_shade, kraft_shade, whole);
    }
    if let Some(right_shade) =
        canvas::rounded_rect(BOX_R - 14.0, BOX_T + 2.0, BOX_R - 1.5, GROUND - 2.0, 3.0)
    {
        cv.fill(&right_shade, rgba(0xC2_81_40, 110), whole);
    }

    // 封箱胶带压在正面正中；开盖时顶部胶带撕裂翻卷
    let tape_top = BOX_T + p.open * 10.0;
    let tape = canvas::rounded_rect(CX - 6.5, tape_top, CX + 6.5, GROUND - 1.5, 2.0)?;
    cv.fill(&tape, rgb(0xF6_DF_AE), whole);
    if p.open > 0.08 {
        let curl = (p.open * 9.0).min(8.0);
        let mut rip = PathBuilder::new();
        rip.move_to(CX - 6.5, tape_top);
        rip.line_to(CX - 2.0, tape_top - curl * 0.5);
        rip.line_to(CX + 2.0, tape_top + 2.5);
        rip.line_to(CX + 6.5, tape_top - curl * 0.4);
        if let Some(rip) = rip.finish() {
            cv.stroke(&rip, rgb(0xD4_B4_7A), 1.8, whole);
        }
    }

    draw_paw(cv, (128.0, 132.0), whole)?;

    // 标签贴在左上，绳子正好从它下面过。
    let sticker = canvas::rounded_rect(44.0, 80.0, 90.0, 103.0, 3.0)?;
    cv.outlined(&sticker, rgb(0xFF_FA_EE), look.outline, 2.0, whole);
    if let Some((font, words)) = label {
        let laid = text::layout(font, 11.0, words, 40.0);
        let at = (67.0 - laid.width / 2.0, 91.5 - laid.height / 2.0);
        text::draw_t(cv, font, &laid, at, rgb(0x6B_4A_31), whole);
    } else {
        // 没有字体就用三道短横线顶替，标签不至于空着。
        for (y, to) in [(86.0, 82.0), (92.0, 82.0), (98.0, 72.0)] {
            if let Some(stroke) = line((52.0, y), (to, y)) {
                cv.stroke(&stroke, rgb(0xB9_AC_98), 2.0, whole);
            }
        }
    }

    // 破洞里露出一截尾巴尖。尾巴先画，洞的后半再压上去，才像从洞里钻出来。
    let mut tail = PathBuilder::new();
    tail.move_to(146.0, 92.0);
    tail.quad_to(154.0, 84.0, 158.0, 70.0);
    if let Some(tail) = tail.finish() {
        cord(cv, &tail, look.fur, look, 5.0, whole);
    }
    let hole = canvas::oval(137.0, 83.0, 155.0, 97.0)?;
    cv.outlined(&hole, rgb(0x3A_26_18), look.outline, 2.0, whole);

    // 盖子从中间接缝劈成两半，各自绕自己那一侧的箱口向上掀开竖起来。
    let hinge = p.open * FLAP_OPEN_DEG;
    let left = canvas::rounded_rect(BOX_L, FLAP_T, CX, FLAP_B, 4.0)?;
    cv.outlined(
        &left,
        kraft_light,
        look.outline,
        LINE,
        place(canvas::rotate_about((BOX_L + 2.0, BOX_T), -hinge)),
    );
    let right = canvas::rounded_rect(CX, FLAP_T, BOX_R, FLAP_B, 4.0)?;
    cv.outlined(
        &right,
        kraft_light,
        look.outline,
        LINE,
        place(canvas::rotate_about((BOX_R - 2.0, BOX_T), hinge)),
    );

    // 十字麻绳与蝴蝶结在盖子打开的头一小段里弹飞，之后不再画。
    if p.open < 0.2 {
        let alpha = ((1.0 - p.open / 0.2) * 255.0) as u8;
        let (across, along, knot) = (
            line((BOX_L, 108.0), (BOX_R, 108.0)),
            // 绳头的圆帽比线宽多出一截，止在箱底上面一点，不伸到箱子外头。
            line((CX, FLAP_T), (CX, GROUND - 3.0)),
            circle((CX, FLAP_T + 1.0), 4.5),
        );
        if let Some(across) = across {
            cv.stroke(&across, look.outline, 8.0, whole);
            cv.stroke(&across, faded(twine, alpha), 5.0, whole);
        }
        if let Some(along) = along {
            cv.stroke(&along, look.outline, 8.0, whole);
            cv.stroke(&along, faded(twine, alpha), 5.0, whole);
        }
        // 两只耳朵各往外翘一点，中间压一个结。
        for side in [-1.0, 1.0] {
            let far = CX + side * 22.0;
            if let Some(ear) = canvas::oval(far - 11.0, FLAP_T - 5.5, far + 11.0, FLAP_T + 7.5) {
                cv.outlined(
                    &ear,
                    faded(twine, alpha),
                    look.outline,
                    2.0,
                    place(canvas::rotate_about((CX, FLAP_T + 1.0), -side * 20.0)),
                );
            }
        }
        if let Some(knot) = knot {
            cv.outlined(&knot, faded(twine, alpha), look.outline, 2.0, whole);
        }
    }
    Some(())
}

/// 落地扬起的灰。`amount` 是浓度，从 1 往 0 走，越走越散越大。
fn draw_dust(cv: &mut Canvas, t: Transform, amount: f32) -> Option<()> {
    if amount <= 0.0 {
        return Some(());
    }
    let spread = 1.0 - amount;
    let alpha = (amount * 105.0) as u8;
    for side in [-1.0, 1.0] {
        // 两团一大一小，贴着箱底两侧往外摊。灰是扁的，越散越扁越淡。
        for (reach, r) in [(56.0, 6.0), (72.0, 4.5)] {
            let x = CX + side * (reach + 9.0 * spread);
            let r = r + 5.0 * spread;
            let puff = canvas::oval(
                x - r * 1.5,
                GROUND - 3.0 - r * 0.7 - 3.0 * spread,
                x + r * 1.5,
                GROUND - 3.0 + r * 0.7 - 3.0 * spread,
            )?;
            cv.fill(&puff, rgba(0xE2_D8_C6, alpha), t);
        }
    }
    Some(())
}

/// 一枚红色爪印，掌心在 `at`。印在箱子正面，像盖上去的戳。
fn draw_paw(cv: &mut Canvas, at: (f32, f32), t: Transform) -> Option<()> {
    let ink = rgb(0xD2_52_4A);
    let pad = canvas::oval(at.0 - 11.0, at.1 - 5.0, at.0 + 11.0, at.1 + 10.0)?;
    cv.fill(&pad, ink, t);
    for (dx, dy, r) in [
        (-13.0, -12.0, 4.5),
        (-4.5, -17.0, 5.0),
        (4.5, -17.0, 5.0),
        (13.0, -12.0, 4.5),
    ] {
        if let Some(toe) = circle((at.0 + dx, at.1 + dy), r) {
            cv.fill(&toe, ink, t);
        }
    }
    Some(())
}

/// 铭牌此刻的样子。刻了什么字另行传给画法，铭牌本身不带字符串。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tag {
    /// 最后一个字砸进去的进度，0 刚落刀，1 刻好了。没有字时无所谓。
    pub engrave: f32,
    /// 绕牌心晃动的角度，度。
    pub tilt: f32,
}

impl Default for Tag {
    fn default() -> Self {
        Tag {
            engrave: 1.0,
            tilt: 0.0,
        }
    }
}

/// 刻字区能刻多宽。八个中文字刚好刻满，两头还给环和鱼尾留着空。
const TAG_TEXT_WIDTH: f32 = 96.0;
/// 刻字的字号，字少时用这么大，字多了按格子的宽度缩。
const TAG_TEXT_SIZE: f32 = 13.0;
/// 铭牌最多刻这么多字，与开箱时名字的上限一致。多出来的不刻。
pub const TAG_MAX_CHARS: usize = 8;
/// 字形的视觉中心离基线多远，按字号的比例估。中文字身坐在基线上方。
const GLYPH_CENTER: f32 = 0.38;

/// 把鱼形铭牌画到画布上，牌心落在 `center`。`name` 是已经刻好的字，
/// 最后一个字按 `engrave` 从大缩小砸进去，没刻完时迸几点金色碎屑。没有字体就只有一道刻槽。
pub fn draw_tag(
    cv: &mut Canvas,
    look: &Look,
    tag: Tag,
    name: &str,
    font: Option<&Font>,
    center: (f32, f32),
) -> Option<()> {
    let engrave = unit01(tag.engrave);
    let tilt = finite(tag.tilt, 0.0).clamp(-15.0, 15.0);
    // 敲字瞬间牌身带轻微弹性缩放回弹
    let bump = if engrave < 1.0 {
        1.0 + 0.045 * (engrave * std::f32::consts::PI).sin()
    } else {
        1.0
    };
    let t = Transform::from_scale(bump, bump)
        .post_concat(canvas::rotate_about((0.0, 0.0), tilt))
        .post_translate(finite(center.0, 0.0), finite(center.1, 0.0));
    let gold = rgb(0xF4_C5_4A);
    let gold_deep = rgb(0xD8_9D_28);
    let gold_hi = rgb(0xFF_F4_C2);

    // 1. 缝线红皮项圈带 + 金属扣环
    let collar = canvas::rounded_rect(64.0, -8.5, 92.0, 8.5, 4.5)?;
    cv.outlined(&collar, rgb(0xD9_48_4F), look.outline, LINE * 0.72, t);
    if let Some(stitch) = line((70.0, 0.0), (86.0, 0.0)) {
        cv.stroke(&stitch, rgba(0xFF_E4_C8, 175), 1.4, t);
    }
    let ring = circle((58.5, 0.0), 5.6)?;
    cv.outlined(&ring, gold_hi, look.outline, 2.2, t);
    if let Some(hole) = circle((58.5, 0.0), 2.3) {
        cv.fill(&hole, rgb(0x6B_4A_22), t);
    }

    // 2. 精致分叉小鱼尾 + 饱满圆润金属鱼身（带倒角高光、底部暖金暗面与内嵌刻线边框）
    let mut tail_pb = PathBuilder::new();
    tail_pb.move_to(-60.0, -3.0);
    tail_pb.quad_to(-75.0, -17.0, -89.5, -12.5);
    tail_pb.quad_to(-80.0, 0.0, -89.5, 12.5);
    tail_pb.quad_to(-75.0, 17.0, -60.0, 3.0);
    tail_pb.close();
    let tail = tail_pb.finish()?;
    let body = canvas::oval(-66.0, -25.5, 55.0, 25.5)?;
    cv.outlined_union(&[&tail, &body], gold, look.outline, LINE, t);

    // 鱼身立体倒角层次：底部暖金阴影 + 顶部抛光反光 + 优雅内框线 + 右侧小鱼眼浮雕
    cv.clipped(&body, t, |layer| {
        if let Some(rim_shade) = canvas::oval(-68.0, 11.0, 56.0, 32.0) {
            layer.fill(&rim_shade, rgba(0xC9_8A_1D, 120), Transform::identity());
        }
        if let Some(gloss) = canvas::oval(-52.0, -22.5, 22.0, -11.5) {
            layer.fill(&gloss, rgba(0xFF_FB_E0, 155), Transform::identity());
        }
        if let Some(inner_ring) = canvas::oval(-58.0, -19.5, 47.0, 19.5) {
            layer.stroke(&inner_ring, gold_deep, 1.4, Transform::identity());
        }
        if let Some(eye) = circle((40.0, -4.5), 2.6) {
            layer.fill(&eye, rgb(0x9E6816), Transform::identity());
        }
    });

    let chars: Vec<char> = name
        .chars()
        .filter(|c| !c.is_control())
        .take(TAG_MAX_CHARS)
        .collect();
    let Some(font) = font.filter(|_| !chars.is_empty()) else {
        // 空白时画一道柔和的铭刻基线
        let groove = line((-46.0, 0.0), (30.0, 0.0))?;
        cv.stroke(&groove, rgb(0xB9_83_2B), 1.4, t);
        return Some(());
    };
    // 字多了就按格子的宽度缩字号，八个字刚好铺满刻字区（避开右侧小鱼眼）
    let size = TAG_TEXT_SIZE.min((TAG_TEXT_WIDTH - 8.0) / chars.len() as f32);
    let advance = |ch: char| text::layout(font, size, &ch.to_string(), f32::MAX).width;
    let widths: Vec<f32> = chars.iter().map(|c| advance(*c)).collect();
    let mut x = -widths.iter().sum::<f32>() / 2.0 - 4.0;
    let ink = rgb(0x6E_44_0E);
    for (i, ch) in chars.iter().enumerate() {
        let width = widths[i];
        let last = i + 1 == chars.len();
        // 最后一字以干脆利落的落印弹跳刻入黄铜，并伴随四角星金光火花
        let zoom = if last {
            1.0 + 0.42 * (1.0 - engrave).powi(2)
        } else {
            1.0
        };
        let laid = text::layout(font, size * zoom, &ch.to_string(), f32::MAX);
        let at = (
            x + width * (1.0 - zoom) / 2.0,
            GLYPH_CENTER * size * zoom - laid.ascent,
        );
        text::draw_t(
            cv,
            font,
            &laid,
            (at.0 + 0.6, at.1 + 1.0),
            rgba(0xFF_F7_CC, 185),
            t,
        );
        text::draw_t(cv, font, &laid, at, ink, t);
        if last && engrave < 1.0 {
            let heart = (x + width / 2.0, 0.0);
            let fade = ((1.0 - engrave) * 255.0) as u8;
            // 中心落印闪光光环
            if let Some(ring) = circle(heart, 3.0 + 13.0 * engrave) {
                cv.stroke(&ring, rgba(0xFF_F2_A6, (fade as f32 * 0.7) as u8), 1.8, t);
            }
            // 四角星金色刻刀火花
            for n in 0..4 {
                let angle = (n as f32 + 0.25) * TAU / 4.0;
                let dist = 5.0 + 15.0 * engrave;
                let sx = heart.0 + angle.cos() * dist;
                let sy = heart.1 + angle.sin() * dist;
                let r = 3.2 * (1.0 - engrave);
                let mut star = PathBuilder::new();
                star.move_to(sx, sy - r);
                star.line_to(sx + r * 0.35, sy - r * 0.35);
                star.line_to(sx + r, sy);
                star.line_to(sx + r * 0.35, sy + r * 0.35);
                star.line_to(sx, sy + r);
                star.line_to(sx - r * 0.35, sy + r * 0.35);
                star.line_to(sx - r, sy);
                star.line_to(sx - r * 0.35, sy - r * 0.35);
                star.close();
                if let Some(star) = star.finish() {
                    cv.fill(&star, rgba(0xFF_F2_A0, fade), t);
                }
            }
        }
        x += width;
    }
    Some(())
}

/// 罐头电话立在地上的那一只，罐底中心落在 `foot`。
pub fn draw_can(cv: &mut Canvas, look: &Look, foot: (f32, f32)) -> Option<()> {
    let t = Transform::identity().post_translate(finite(foot.0, 0.0), finite(foot.1, 0.0));
    let tin = rgb(0xCB_D1_D8);
    let body = canvas::rounded_rect(-19.0, -46.0, 19.0, 0.0, 5.0)?;
    cv.outlined(&body, tin, look.outline, LINE, t);
    let band = canvas::rounded_rect(-19.0, -34.0, 19.0, -16.0, 1.0)?;
    cv.fill(&band, rgb(0xE2_5D_5D), t);
    let rim = canvas::oval(-19.0, -53.0, 19.0, -39.0)?;
    cv.outlined(&rim, rgb(0xA9_B1_BA), look.outline, LINE, t);
    let tab = circle((5.0, -46.0), 4.0)?;
    cv.stroke(&tab, look.outline, 2.0, t);
    Some(())
}

/// 罐头电话的线，从 `from` 牵到 `to`，中间往下垂 `sag` 个逻辑像素。
pub fn draw_string(
    cv: &mut Canvas,
    look: &Look,
    from: (f32, f32),
    to: (f32, f32),
    sag: f32,
) -> Option<()> {
    let from = (finite(from.0, 0.0), finite(from.1, 0.0));
    let to = (finite(to.0, 0.0), finite(to.1, 0.0));
    let mid = (
        (from.0 + to.0) / 2.0,
        (from.1 + to.1) / 2.0 + finite(sag, 0.0).max(0.0),
    );
    let mut pb = PathBuilder::new();
    pb.move_to(from.0, from.1);
    pb.quad_to(mid.0, mid.1, to.0, to.1);
    let path = pb.finish()?;
    cv.stroke(&path, look.outline, 3.6, Transform::identity());
    cv.stroke(&path, rgb(0xF4_EF_E2), 1.6, Transform::identity());
    Some(())
}

/// 断线的波纹：圆圈散成一圈锯齿。
fn jagged_ring(radius: f32) -> Option<Path> {
    const TEETH: usize = 12;
    let mut pb = PathBuilder::new();
    for i in 0..=TEETH {
        let angle = i as f32 / TEETH as f32 * TAU;
        let r = if i % 2 == 0 { radius } else { radius * 0.62 };
        let (x, y) = (angle.cos() * r, angle.sin() * r);
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    pb.close();
    pb.finish()
}

/// 从 `top` 往上飘的信号波纹，三圈循环。`phase` 是循环进度，`signal` 0 是断线，1 是满格。
/// 信号不足一半时圆圈散成锯齿，颜色发灰。
pub fn draw_waves(cv: &mut Canvas, top: (f32, f32), phase: f32, signal: f32) -> Option<()> {
    let phase = finite(phase, 0.0).rem_euclid(1.0);
    let signal = unit01(signal);
    let top = (finite(top.0, 0.0), finite(top.1, 0.0));
    let color = mix(rgb(0xB9_BE_C6), rgb(0xFF_CC_4D), signal);
    for i in 0..3 {
        let p = (phase + i as f32 / 3.0).rem_euclid(1.0);
        let rise = p * 64.0;
        let radius = 5.0 + p * 22.0;
        let alpha = ((1.0 - p) * (120.0 + 135.0 * signal)) as u8;
        let ring = if signal < 0.5 {
            jagged_ring(radius)
        } else {
            circle((0.0, 0.0), radius)
        }?;
        cv.stroke(
            &ring,
            faded(color, alpha),
            2.6,
            Transform::from_translate(top.0, top.1 - rise),
        );
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Frame;

    fn frame_at(scale: f32, draw: impl FnOnce(&mut Canvas)) -> Frame {
        let mut cv = Canvas::new(192, 192, scale).unwrap();
        draw(&mut cv);
        cv.into_frame()
    }

    fn package_frame(package: Package) -> Frame {
        let look = Look::orange();
        frame_at(1.0, |cv| {
            draw_package(cv, &look, package, None, (0.0, 0.0)).unwrap()
        })
    }

    fn tag_frame(name: &str, font: Option<&Font>) -> Frame {
        let look = Look::orange();
        frame_at(1.0, |cv| {
            draw_tag(cv, &look, Tag::default(), name, font, (96.0, 96.0)).unwrap()
        })
    }

    #[test]
    fn out_of_range_package_params_are_tidied() {
        let p = Package {
            lift: f32::NAN,
            squash: f32::INFINITY,
            tilt: f32::NEG_INFINITY,
            open: 2.0,
            dust: -1.0,
        }
        .tidied();
        // 不是有限数的一律回到默认值，越界的才夹到边上。
        assert_eq!(
            p,
            Package {
                lift: 0.0,
                squash: 1.0,
                tilt: 0.0,
                open: 1.0,
                dust: 0.0
            }
        );
    }

    #[test]
    fn the_package_sits_on_the_ground_and_takes_it_along() {
        let ground = GROUND as i32;
        let (_, _, _, bottom) = package_frame(Package::default()).opaque_bounds().unwrap();
        // 描边压在轮廓上，有一半在箱子外面。
        assert!((bottom - ground).abs() <= 2, "箱底在 {bottom}");
        let lifted = package_frame(Package {
            lift: 40.0,
            ..Package::default()
        });
        let (_, _, _, bottom) = lifted.opaque_bounds().unwrap();
        assert!(
            (bottom - (ground - 40)).abs() <= 2,
            "抬起来之后箱底在 {bottom}"
        );
    }

    #[test]
    fn the_lid_opens_upward_and_stays_in_frame() {
        let (_, t, _, _) = package_frame(Package::default()).opaque_bounds().unwrap();
        let (ol, ot, or, ob) = package_frame(Package {
            open: 1.0,
            ..Package::default()
        })
        .opaque_bounds()
        .unwrap();
        // 盖子往上掀，整体变高；两半略往外斜，但都在画布里。
        assert!(ot < t - 20, "合着顶在 {t}，开盖后顶在 {ot}");
        assert!(ol >= 0 && or <= 192 && ot >= 0, "{ol}..{or}，顶在 {ot}");
        assert!(ob <= GROUND as i32 + 2, "底在 {ob}");
    }

    #[test]
    fn a_package_full_of_nan_still_draws() {
        let wild = Package {
            lift: f32::NAN,
            squash: f32::NAN,
            tilt: f32::NAN,
            open: f32::NAN,
            dust: f32::NAN,
        };
        assert_eq!(wild.tidied(), Package::default());
        assert!(package_frame(wild).opaque_bounds().is_some());
    }

    #[test]
    fn a_blank_tag_is_a_plate_with_a_groove() {
        let (l, t, r, b) = tag_frame("", None).opaque_bounds().unwrap();
        // 鱼尾在左，项圈在右，牌心落在画布正中。
        assert!(
            (l - (96 - 93)).abs() <= 1 && (r - (96 + 93)).abs() <= 1,
            "{l}..{r}"
        );
        assert!(t >= 96 - 30 && b <= 96 + 30, "{t}..{b}");
    }

    #[test]
    fn words_are_engraved_inside_the_plate() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let blank = tag_frame("", Some(&font));
        let named = tag_frame("一二三四五六七八", Some(&font));
        let (l, t, r, b) = blank.opaque_bounds().unwrap();
        let (nl, nt, nr, nb) = named.opaque_bounds().unwrap();
        // 八个字刻满也不伸出牌子。
        assert!(
            nl >= l && nt >= t && nr <= r && nb <= b,
            "{nl},{nt},{nr},{nb} 对 {l},{t},{r},{b}"
        );
        assert_ne!(named.rgba, blank.rgba, "刻了字的牌子和空牌子总得不一样");
    }

    #[test]
    fn the_last_word_lands_big_then_settles() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let look = Look::orange();
        let settled = tag_frame("团子", Some(&font));
        let landing = frame_at(1.0, |cv| {
            draw_tag(
                cv,
                &look,
                Tag {
                    engrave: 0.5,
                    tilt: 0.0,
                },
                "团子",
                Some(&font),
                (96.0, 96.0),
            )
            .unwrap()
        });
        // 字还没落定、碎屑还在飞，画面和刻好的不一样。
        assert_ne!(landing.rgba, settled.rgba);
    }

    #[test]
    fn waves_rise_above_their_source_and_stay_in_frame() {
        for signal in [0.0, 0.49, 0.5, 1.0] {
            for phase in [0.0, 0.33, 0.66, f32::NAN] {
                let frame = frame_at(1.0, |cv| {
                    draw_waves(cv, (96.0, GROUND), phase, signal).unwrap()
                });
                let (l, t, r, b) = frame.opaque_bounds().unwrap();
                assert!(
                    t < GROUND as i32 - 30,
                    "phase {phase} signal {signal} 顶在 {t}"
                );
                assert!(l >= 0 && r <= 192, "phase {phase} signal {signal} {l}..{r}");
                assert!(
                    b <= GROUND as i32 + 6,
                    "phase {phase} signal {signal} 底在 {b}"
                );
            }
        }
    }

    #[test]
    fn the_can_phone_draws_whatever_the_sag() {
        let look = Look::orange();
        for sag in [26.0, f32::NAN, -5.0] {
            let frame = frame_at(1.0, |cv| {
                draw_can(cv, &look, (96.0, GROUND)).unwrap();
                draw_string(cv, &look, (108.0, 106.0), (186.0, 34.0), sag).unwrap()
            });
            assert!(frame.opaque_bounds().is_some(), "垂度 {sag}");
        }
    }
    /// 每个道具的落点沾上 NaN 或无穷时，回到原点照画，画布里总有东西。
    #[test]
    fn an_unfinite_position_falls_back_to_the_origin() {
        let look = Look::orange();
        let (nan, inf) = (f32::NAN, f32::INFINITY);
        for frame in [
            frame_at(1.0, |cv| {
                draw_package(cv, &look, Package::default(), None, (nan, inf)).unwrap()
            }),
            frame_at(1.0, |cv| {
                draw_tag(cv, &look, Tag::default(), "", None, (nan, 96.0)).unwrap()
            }),
            frame_at(1.0, |cv| draw_can(cv, &look, (96.0, inf)).unwrap()),
            frame_at(1.0, |cv| {
                draw_string(cv, &look, (96.0, nan), (inf, 150.0), 26.0).unwrap()
            }),
            frame_at(1.0, |cv| draw_waves(cv, (nan, 150.0), 0.0, 1.0).unwrap()),
        ] {
            assert!(frame.opaque_bounds().is_some());
        }
    }
}
