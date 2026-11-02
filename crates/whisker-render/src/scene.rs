//! 整窗合成：上面 96 给气泡，下面 192 是猫。窗口的像素就是这里画出来的。

use std::io;

use whisker_core::{
    behavior::{OccluderStyle, WindowOccluder},
    onboard::OnboardVisual,
    pose::{CAT_TOP, Pose, SCENE_SIZE},
    rig::RigPose,
    stage_prop::PropLayer,
};

use crate::{
    bubble::{self, BubbleHit, BubbleKind, BubbleRect, BubbleStyle, SpeechBubble},
    canvas::Canvas,
    cat::{self, Look},
    stage_prop,
    text::Font,
};

/// 气泡留白与最大宽度，逻辑像素。宽度留出两侧，气泡才不会顶到窗口边。
const BUBBLE_MARGIN: f32 = 6.0;
/// 气泡与猫耳朵之间的空隙。
const BUBBLE_GAP: f32 = 4.0;
/// 窗后阴影穿行模式下的默认轮廓透明度倍率（约 24%，模拟窗帘后淡影）。
pub const SHADOW_OCCLUDER_ALPHA: f32 = 0.24;

/// 画好的整窗。
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub frame: crate::frame::Frame,
    /// 气泡尾巴尖的逻辑坐标，没有气泡时是 None。
    pub bubble_tail: Option<(f32, f32)>,
    /// 气泡主体在 `192×288` 逻辑画布内的命中矩形（不含向下尾巴），没有气泡时是 None。
    pub bubble_rect: Option<BubbleRect>,
    /// 气泡内可点击动作按钮在 `192×288` 逻辑画布内的命中矩形列表。
    pub bubble_actions: Vec<BubbleHit>,
}

/// 画一整窗：猫加上它此刻说的话。没有话或没有字体就只有猫，窗口的大小不变。
/// 运行时的每一帧都从这里出，所以窗口始终是整窗那么大，说话时猫不会上下跳。
pub fn render(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_with_onboard(pose, look, speech, None, font, scale)
}

/// 画一整窗，并叠加首次开箱道具（包裹、鱼形铭牌、天线星芒与信号波纹）。
pub fn render_with_onboard(
    pose: &Pose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    let rig = RigPose::from_pose(pose);
    render_rig_with_onboard(&rig, look, speech, onboard, font, scale)
}

/// 按连续骨骼姿态画一整窗。
pub fn render_rig(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_rig_with_onboard(rig, look, speech, None, font, scale)
}

/// 按连续骨骼姿态画一整窗，并叠加首次开箱道具（包裹、鱼形铭牌、天线星芒与信号波纹）。
pub fn render_rig_with_onboard(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    render_rig_with_onboard_and_occluder(rig, look, speech, onboard, font, scale, None)
}

/// 按连续骨骼姿态画一整窗，并在画完猫、贴气泡前按窗口局部遮挡矩形清零或淡化被遮挡躯干。
pub fn render_rig_with_onboard_and_occluder(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluder: Option<WindowOccluder>,
) -> io::Result<Scene> {
    let slice = occluder.as_slice();
    render_rig_with_onboard_and_occluders(rig, look, speech, onboard, font, scale, slice)
}

/// 按连续骨骼姿态画一整窗，并在画完猫、贴气泡前一次性应用多个窗口局部遮挡矩形（阴影按并集计算）。
pub fn render_rig_with_onboard_and_occluders(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
) -> io::Result<Scene> {
    let bubble = speech.map(|text| SpeechBubble::new(text, BubbleKind::Passive));
    render_rig_with_speech(rig, look, bubble, onboard, font, scale, occluders)
}

/// 按连续骨骼姿态画一整窗，并指定发言气泡交互档位（不含开箱道具）。
pub fn render_rig_with_bubble_kind(
    rig: &RigPose,
    look: &Look,
    speech: Option<&str>,
    kind: BubbleKind,
    font: Option<&Font>,
    scale: f32,
) -> io::Result<Scene> {
    let bubble = speech.map(|text| SpeechBubble::new(text, kind));
    render_rig_with_speech(rig, look, bubble, None, font, scale, &[])
}

/// 按连续骨骼姿态画一整窗，支持指定三档发言气泡、开箱道具与多个窗口局部遮挡矩形。
pub fn render_rig_with_speech(
    rig: &RigPose,
    look: &Look,
    speech: Option<SpeechBubble<'_>>,
    onboard: Option<&OnboardVisual>,
    font: Option<&Font>,
    scale: f32,
    occluders: &[WindowOccluder],
) -> io::Result<Scene> {
    let rig = cat::finite_rig(*rig);
    let rig = &rig;
    let (w, h) = (SCENE_SIZE.0 as u32, SCENE_SIZE.1 as u32);
    let mut cv = Canvas::new(w, h, scale).ok_or_else(|| io::Error::other("窗口尺寸非法"))?;
    if let Some(ob) = onboard {
        stage_prop::draw_onboard_layer(&mut cv, look, rig, ob, font, PropLayer::BehindCat);
    }

    let show_cat = onboard.is_none_or(|ob| ob.show_cat);
    if show_cat {
        cat::draw_rig_at(&mut cv, rig, look, (0.0, CAT_TOP))
            .ok_or_else(|| io::Error::other("猫没画出来"))?;
    }
    if !occluders.is_empty() {
        let mut shadows = Vec::new();
        for occ in occluders {
            match occ.style {
                OccluderStyle::Hide => {
                    cv.clear_pixel_rect(occ.rect.x, occ.rect.y, occ.rect.w, occ.rect.h);
                }
                OccluderStyle::Shadow => {
                    shadows.push((occ.rect.x, occ.rect.y, occ.rect.w, occ.rect.h));
                }
            }
        }
        if !shadows.is_empty() {
            cv.shadow_pixel_rects(&shadows, SHADOW_OCCLUDER_ALPHA);
        }
    }

    if let Some(ob) = onboard {
        stage_prop::draw_onboard_layer(&mut cv, look, rig, ob, font, PropLayer::InFrontOfCat);
    }

    // 第三幕鱼形铭牌占着气泡区，只有出错提示或确认话术才叠加气泡，避免把铭牌盖住。
    let suppress_hint = onboard
        .and_then(|ob| ob.tag.as_ref())
        .is_some_and(|tag| tag.dimmed && speech.is_some_and(|s| s.text == "点铭牌开始刻"));
    let (mut bubble_tail, mut bubble_rect, mut bubble_actions) = (None, None, Vec::new());
    if !suppress_hint
        && let Some((msg, font)) = speech.filter(|s| !s.text.trim().is_empty()).zip(font)
    {
        let bubble = fit_bubble(msg, font, scale)?;
        let head_x = rig.head_in_canvas().0;
        let max_x = (SCENE_SIZE.0 - bubble.width - BUBBLE_MARGIN).max(BUBBLE_MARGIN);
        let x = (head_x - bubble.width / 2.0).clamp(BUBBLE_MARGIN, max_x);
        let y = bubble_top(bubble.height);
        cv.paste(&bubble.pixmap, x, y);
        bubble_tail = Some((x + bubble.tail.0, y + bubble.tail.1));
        bubble_rect = Some(BubbleRect::new(x, y, bubble.width, bubble.body_height));
        bubble_actions = bubble
            .actions
            .into_iter()
            .map(|hit| BubbleHit {
                action: hit.action,
                rect: hit.rect.translated(x, y),
            })
            .collect();
    }
    Ok(Scene {
        frame: cv.into_frame(),
        bubble_tail,
        bubble_rect,
        bubble_actions,
    })
}

/// 气泡顶边的纵坐标。排得下就与猫耳朵之间留一道缝；最矮字号还排不下就贴着窗口顶，
/// 宁可盖住猫，也不能让开头几行被窗口上边裁掉。
fn bubble_top(height: f32) -> f32 {
    (CAT_TOP - BUBBLE_GAP - height).max(0.0)
}

/// 画好的气泡，带着能直接贴上画布的像素与动作命中区。
struct FittedBubble {
    pixmap: tiny_skia::Pixmap,
    width: f32,
    height: f32,
    body_height: f32,
    tail: (f32, f32),
    actions: Vec<BubbleHit>,
}

/// 先按正常字号排，气泡高过预留空间就缩一号再排。
fn fit_bubble(msg: SpeechBubble<'_>, font: &Font, scale: f32) -> io::Result<FittedBubble> {
    // 文字区宽度要扣掉窗口两侧留白和气泡自己的内边距，气泡整体才塞得进窗口。
    let style = BubbleStyle::default();
    let max_width = SCENE_SIZE.0 - BUBBLE_MARGIN * 2.0 - style.padding * 2.0;
    let budget = CAT_TOP - BUBBLE_GAP - BUBBLE_MARGIN;
    let size = bubble::fit_font_size(msg.text, font, max_width, budget, &style, msg.kind);
    let max_h = (msg.kind == bubble::BubbleKind::AckRequired).then_some(SCENE_SIZE.1);
    let b = bubble::render_with_kind_bounded(
        msg.text, font, size, max_width, scale, &style, msg.kind, max_h,
    )?;
    let size_px = tiny_skia::IntSize::from_wh(b.frame.width, b.frame.height)
        .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
    let pixmap = tiny_skia::Pixmap::from_vec(b.frame.rgba, size_px)
        .ok_or_else(|| io::Error::other("气泡尺寸非法"))?;
    Ok(FittedBubble {
        pixmap,
        width: b.width,
        height: b.height,
        body_height: b.body_height,
        tail: b.tail,
        actions: b.actions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;

    fn bottom_of(pose: &Pose) -> i32 {
        let mut cv = Canvas::new(192, 288, 1.0).unwrap();
        cat::draw_at(&mut cv, pose, &Look::orange(), (0.0, CAT_TOP)).unwrap();
        cv.into_frame().opaque_bounds().unwrap().3
    }

    #[test]
    fn pivots_follow_the_cat_into_the_scene() {
        let plain = bottom_of(&Pose::default());
        // 压扁绕脚底算：猫画在窗口下半截时脚也要钉在原地，不能绕 150 那条线缩。
        // 脚底是抗锯齿的描边，压扁后落在半像素上会差一行。
        let squashed = bottom_of(&Pose {
            body_squash: 0.7,
            ..Pose::default()
        });
        assert!((plain - squashed).abs() <= 1, "脚底 {plain} 对 {squashed}");
        // 歪头绕脖子算：头只该在脖子上转一转，不该整颗横着甩出去。
        let centroid = |tilt: f32| -> f32 {
            let mut cv = Canvas::new(192, 288, 1.0).unwrap();
            cat::draw_at(
                &mut cv,
                &Pose {
                    head_tilt: tilt,
                    ..Pose::default()
                },
                &Look::orange(),
                (0.0, CAT_TOP),
            )
            .unwrap();
            let f = cv.into_frame();
            let mut sum = 0u64;
            let mut n = 0u64;
            for i in 0..f.rgba.len() / 4 {
                // 纯黑瞳孔只在头上有，拿它当头的位置。
                if f.rgba[i * 4..i * 4 + 4] == [0x16, 0x12, 0x12, 255] {
                    sum += (i % f.width as usize) as u64;
                    n += 1;
                }
            }
            assert!(n > 0);
            sum as f32 / n as f32
        };
        let shift = (centroid(10.0) - centroid(0.0)).abs();
        assert!(shift < 6.0, "歪头把纹挪了 {shift}");
    }

    #[test]
    fn bubble_stays_inside_the_scene() {
        // 测试环境不一定有中文字体，没有就只验证不 panic 的路径。
        let Ok(font) = Font::load_system() else {
            return;
        };
        let cases: [(&str, bool); 5] = [
            ("", false),
            ("   \n  ", false),
            ("喵", true),
            (&"很长".repeat(80), true),
            (&"word ".repeat(60), true),
        ];
        for (text, visible) in cases {
            for flip in [false, true] {
                let scene = super::render(
                    &Pose {
                        flip,
                        ..Pose::default()
                    },
                    &Look::orange(),
                    Some(text),
                    Some(&font),
                    1.0,
                )
                .unwrap();
                assert_eq!((scene.frame.width, scene.frame.height), (192, 288));
                // 气泡区是上面 96 行，猫在下面。空话不出气泡，有话一定有像素。
                let bubble_pixels = (0..96 * 192)
                    .filter(|i| scene.frame.rgba[i * 4 + 3] != 0)
                    .count();
                assert_eq!(bubble_pixels > 0, visible, "{text:?} flip={flip}");
                let head_x = if flip { 191 - 134 } else { 134 };
                assert!(scene.frame.is_opaque_at(head_x, 96 + 66));
                if visible {
                    let tail = scene.bubble_tail.unwrap();
                    assert!((0.0..=192.0).contains(&tail.0));
                    // 一两行的话尾巴指着猫耳朵上方；话太长时气泡贴着窗口顶往下长，尾巴会压到猫身上。
                    let short = text.chars().count() <= 28;
                    assert_eq!(tail.1 <= CAT_TOP, short, "{text:?} flip={flip}");
                }
            }
        }
    }

    #[test]
    fn tall_bubble_keeps_its_top_inside_the_window() {
        // 排得下就与猫耳朵留缝，排不下就贴着窗口顶，不能让第一行被窗口边裁掉。
        assert_eq!(bubble_top(52.0), 40.0);
        assert_eq!(bubble_top(86.0), BUBBLE_MARGIN);
        assert_eq!(bubble_top(120.0), 0.0);
    }

    #[test]
    fn onboard_props_render_distinct_frames_for_package_tag_and_call() {
        use whisker_core::onboard::{CallVisual, PackageVisual, TagVisual};
        let look = Look::orange();
        let pose = Pose::default();
        let plain = render(&pose, &look, None, None, 1.0).unwrap();
        let pkg = render_with_onboard(
            &pose,
            &look,
            None,
            Some(&OnboardVisual {
                show_cat: false,
                package: Some(PackageVisual {
                    lift: 0.0,
                    squash: 1.0,
                    tilt: 0.0,
                    open: 0.0,
                    dust: 0.5,
                    offset_x: 0.0,
                    show_label: true,
                    note: Some("橘猫\n1岁".to_string()),
                    in_front_of_cat: true,
                }),
                tag: None,
                call: None,
            }),
            None,
            1.0,
        )
        .unwrap();
        assert!(pkg.frame.opaque_bounds().is_some());
        assert_ne!(pkg.frame.rgba, plain.frame.rgba);

        let tag = render_with_onboard(
            &pose,
            &look,
            None,
            Some(&OnboardVisual {
                show_cat: true,
                package: None,
                tag: Some(TagVisual {
                    name: "团子".into(),
                    engrave: 1.0,
                    tilt: 0.0,
                    erase: 1.0,
                    dimmed: false,
                    caret_on: false,
                }),
                call: None,
            }),
            None,
            1.0,
        )
        .unwrap();
        assert_ne!(tag.frame.rgba, plain.frame.rgba);

        let call = render_with_onboard(
            &pose,
            &look,
            None,
            Some(&OnboardVisual {
                show_cat: true,
                package: None,
                tag: None,
                call: Some(CallVisual {
                    phase: 0.3,
                    signal: 1.0,
                    calling: false,
                }),
            }),
            None,
            1.0,
        )
        .unwrap();
        assert_ne!(call.frame.rgba, plain.frame.rgba);
    }

    #[test]
    fn occluder_hides_body_keeps_head_and_bubble_intact() {
        let rig = RigPose::from_pose(&Pose::default());
        let occ = whisker_core::geom::Rect::new(0, 0, 112, 288);
        let font = Font::load_system().ok();
        let speech = font.as_ref().map(|_| "探头看看");
        let plain = render_rig_with_onboard_and_occluder(
            &rig,
            &Look::orange(),
            speech,
            None,
            font.as_ref(),
            1.0,
            None,
        )
        .unwrap();
        let clipped = render_rig_with_onboard_and_occluder(
            &rig,
            &Look::orange(),
            speech,
            None,
            font.as_ref(),
            1.0,
            Some(WindowOccluder {
                rect: occ,
                style: OccluderStyle::Hide,
            }),
        )
        .unwrap();
        assert!(plain.frame.is_opaque_at(85, 96 + 108));
        assert!(
            !clipped.frame.is_opaque_at(85, 96 + 108),
            "躯干应被清零透明"
        );
        assert!(clipped.frame.is_opaque_at(134, 96 + 66), "头部应保持不透明");
        let shadowed = render_rig_with_onboard_and_occluder(
            &rig,
            &Look::orange(),
            speech,
            None,
            font.as_ref(),
            1.0,
            Some(WindowOccluder {
                rect: occ,
                style: OccluderStyle::Shadow,
            }),
        )
        .unwrap();
        let body_idx = ((96 + 108) * 192 + 85) * 4;
        let head_idx = ((96 + 66) * 192 + 134) * 4;
        assert!(shadowed.frame.rgba[body_idx + 3] > 0 && shadowed.frame.rgba[body_idx + 3] < 80);
        assert!(shadowed.frame.rgba[body_idx] <= shadowed.frame.rgba[body_idx + 3]);
        assert_eq!(
            &shadowed.frame.rgba[head_idx..head_idx + 4],
            &plain.frame.rgba[head_idx..head_idx + 4],
            "阴影遮挡不应改动露出头部"
        );
        if font.is_some() {
            let top_bytes = 64 * 192 * 4;
            assert_eq!(
                plain.frame.rgba[..top_bytes],
                clipped.frame.rgba[..top_bytes],
                "气泡应在遮挡清零后合成而不被裁切"
            );
            assert_eq!(
                plain.frame.rgba[..top_bytes],
                shadowed.frame.rgba[..top_bytes],
                "气泡应在阴影遮挡后合成而不被变暗"
            );
        }
    }

    #[test]
    fn three_bubble_kinds_report_hit_rects_inside_scene() {
        let Ok(font) = Font::load_system() else {
            return;
        };
        let rig = RigPose::from_pose(&Pose::default());
        let look = Look::orange();
        let legacy = render_rig(&rig, &look, Some("喵~"), Some(&font), 1.0).unwrap();
        let passive = render_rig_with_bubble_kind(
            &rig,
            &look,
            Some("喵~"),
            BubbleKind::Passive,
            Some(&font),
            1.0,
        )
        .unwrap();
        assert_eq!(legacy.frame.rgba, passive.frame.rgba);
        assert!(passive.bubble_rect.is_some());
        assert!(passive.bubble_actions.is_empty());

        let none = render_rig_with_bubble_kind(
            &rig,
            &look,
            Some("  "),
            BubbleKind::AckRequired,
            Some(&font),
            1.0,
        )
        .unwrap();
        assert!(none.bubble_rect.is_none() && none.bubble_actions.is_empty());

        let inter = render_rig_with_bubble_kind(
            &rig,
            &look,
            Some("聊聊吗"),
            BubbleKind::Interactive,
            Some(&font),
            1.0,
        )
        .unwrap();
        let ir = inter.bubble_rect.unwrap();
        assert!(ir.x >= 0.0 && ir.right() <= SCENE_SIZE.0 && ir.y >= 0.0 && ir.bottom() <= CAT_TOP);
        assert!(inter.bubble_actions.is_empty());

        let ack = render_rig_with_bubble_kind(
            &rig,
            &look,
            Some("到点吃药啦，记得喝温水"),
            BubbleKind::AckRequired,
            Some(&font),
            1.0,
        )
        .unwrap();
        let ar = ack.bubble_rect.unwrap();
        assert!(
            ar.x >= 0.0
                && ar.right() <= SCENE_SIZE.0
                && ar.y >= 0.0
                && ack.bubble_tail.unwrap().1 <= CAT_TOP
        );
        assert_eq!(ack.bubble_actions.len(), 1);
        assert_eq!(ack.bubble_actions[0].action, bubble::BubbleAction::Ack);
        assert!(ar.contains_rect(ack.bubble_actions[0].rect));

        // 超长提醒文案保顶并对高度封顶，按钮命中区始终完整落在气泡主体与 288px 画布内。
        let long_ack = render_rig_with_bubble_kind(
            &rig,
            &look,
            Some(&"记得按时吃药喝温水，".repeat(40)),
            BubbleKind::AckRequired,
            Some(&font),
            1.0,
        )
        .unwrap();
        let lr = long_ack.bubble_rect.unwrap();
        assert_eq!(lr.y, 0.0);
        let btn = long_ack.bubble_actions[0].rect;
        assert!(lr.contains_rect(btn) && btn.bottom() <= SCENE_SIZE.1);
    }
}
