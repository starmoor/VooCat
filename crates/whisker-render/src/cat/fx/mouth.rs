//! 默认猫连续张嘴与卷舌绘制：柔和猫唇上沿、口腔、小虎牙与大哈欠卷舌。

use crate::cat::*;

/// 连续张嘴（供打哈欠及后续进食/喵叫/轻惊共用）：柔和猫唇上沿、深玫瑰红口腔、内卷粉舌与微露小虎牙。
pub(in crate::cat) fn draw_open_mouth(cv: &mut Canvas, open: f32, look: &Look, head_t: Transform) {
    draw_open_mouth_with_tongue(cv, open, 0.0, look, head_t);
}

/// 连续张嘴并按需叠加卷出下唇的大哈欠粉舌；仅在大幅张嘴（`open > 0.50`）且 `tongue_out > 0.05` 时生效，避免影响喝水/咀嚼/普通哈欠。
pub(in crate::cat) fn draw_open_mouth_with_tongue(
    cv: &mut Canvas,
    open: f32,
    tongue_out: f32,
    look: &Look,
    head_t: Transform,
) {
    let o = open.clamp(0.0, 1.0);
    if o <= 0.08 {
        return;
    }
    let curl = if tongue_out > 0.05 && o > 0.50 {
        (((tongue_out - 0.05) / 0.95) * ((o - 0.50) / 0.35)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = 134.0;
    let top_y = 83.4;
    let (rx, depth) = if curl > 0.0 {
        (
            4.8 + 6.4 * o + 1.2 * curl * o,
            2.6 + 12.2 * o + 1.4 * curl * o,
        )
    } else {
        (4.8 + 6.4 * o, 2.6 + 12.2 * o)
    };
    let bot_y = top_y + depth;
    let side_y = top_y + 1.8 + 1.6 * o;

    let mut mb = PathBuilder::new();
    mb.move_to(cx, top_y);
    mb.quad_to(cx + rx * 0.48, top_y - 0.6 + 1.0 * o, cx + rx, side_y);
    mb.cubic_to(
        cx + rx * 1.04,
        top_y + depth * 0.72,
        cx + rx * 0.52,
        bot_y,
        cx,
        bot_y,
    );
    mb.cubic_to(
        cx - rx * 0.52,
        bot_y,
        cx - rx * 1.04,
        top_y + depth * 0.72,
        cx - rx,
        side_y,
    );
    mb.quad_to(cx - rx * 0.48, top_y - 0.6 + 1.0 * o, cx, top_y);
    mb.close();
    let Some(mouth) = mb.finish() else {
        return;
    };

    cv.fill(&mouth, rgb(0x9E_3B_44), head_t);
    cv.clipped(&mouth, head_t, |layer| {
        let t_rx = rx * 0.78;
        let t_top = top_y + depth * (0.48 - 0.08 * o);
        let t_bot = bot_y + 2.2;
        if let Some(tongue) = canvas::oval(cx - t_rx, t_top, cx + t_rx, t_bot) {
            layer.fill(&tongue, look.pink, Transform::identity());
            let mut crease = PathBuilder::new();
            crease.move_to(cx, t_top + 1.0);
            crease.quad_to(cx - 0.6, (t_top + bot_y) * 0.5, cx, bot_y - 0.6);
            if let Some(c) = crease.finish() {
                layer.stroke(&c, rgb(0xD8_6B_67), 1.05, Transform::identity());
            }
        }
        let fang_w = ((o - 0.45) / 0.35).clamp(0.0, 1.0);
        if fang_w > 0.01 {
            let fh = 2.4 * fang_w;
            let fw = 1.45;
            for side in [-1.0f32, 1.0] {
                let fx = cx + side * rx * 0.52;
                let fy = top_y + 0.5;
                if let Some(fang) = canvas::rounded_tri(
                    (fx - fw, fy),
                    (fx + fw, fy),
                    (fx - side * 0.2, fy + fh),
                    0.55,
                ) {
                    layer.fill(&fang, rgba(0xFF_FA_F2, 240), Transform::identity());
                }
            }
        }
    });
    cv.stroke(&mouth, look.outline, 1.75, head_t);

    if curl > 0.05 {
        let tw = rx * (0.58 + 0.08 * curl);
        let base_y = bot_y - 3.8;
        let tip_x = cx + 0.8 * curl;
        let tip_y = bot_y + 3.0 * curl * o;
        let mut fill_pb = PathBuilder::new();
        fill_pb.move_to(cx - tw, base_y);
        fill_pb.cubic_to(
            cx - tw * 0.95,
            tip_y + 0.4,
            tip_x - tw * 0.55,
            tip_y + 1.0,
            tip_x,
            tip_y,
        );
        fill_pb.cubic_to(
            tip_x + tw * 0.65,
            tip_y + 0.6,
            cx + tw * 1.15,
            tip_y - 0.8,
            cx + tw,
            base_y,
        );
        fill_pb.close();
        if let Some(tip_fill) = fill_pb.finish() {
            cv.fill(&tip_fill, look.pink, head_t);
            if let Some(hi) = canvas::oval(
                tip_x - tw * 0.46,
                tip_y - 3.2 * curl,
                tip_x + tw * 0.46,
                tip_y - 0.8 * curl,
            ) {
                cv.fill(&hi, rgba(0xFF_C4_C8, (190.0 * curl) as u8), head_t);
            }
            let mut crease = PathBuilder::new();
            crease.move_to(cx, base_y - 1.2);
            crease.quad_to(
                cx + 0.5 * curl,
                (base_y + tip_y) * 0.5,
                tip_x - 0.2,
                tip_y - 1.4,
            );
            if let Some(c) = crease.finish() {
                cv.stroke(&c, rgb(0xD8_6B_67), 1.0, head_t);
            }
        }
        let mut rim_pb = PathBuilder::new();
        rim_pb.move_to(cx - tw, base_y + 1.0);
        rim_pb.cubic_to(
            cx - tw * 0.95,
            tip_y + 0.4,
            tip_x - tw * 0.55,
            tip_y + 1.0,
            tip_x,
            tip_y,
        );
        rim_pb.cubic_to(
            tip_x + tw * 0.65,
            tip_y + 0.6,
            cx + tw * 1.15,
            tip_y - 0.8,
            cx + tw,
            base_y + 1.0,
        );
        if let Some(rim) = rim_pb.finish() {
            cv.stroke(&rim, look.outline, 1.45, head_t);
        }
    }
}
