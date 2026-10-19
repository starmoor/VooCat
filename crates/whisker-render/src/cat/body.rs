//! 默认猫的躯干包络、关节四肢、肉垫与四节点尾巴绘制。

use super::*;

/// 统一脊椎包络躯干：根据 `pelvis`、`chest`、`torso_back_arch`、`torso_belly_drop` 与
/// `sit_blend`/`lie_blend` 连续生成，站/坐/趴以及任意过渡中间态都有饱满流畅的轮廓。
/// 躯干包络的 4 段顺时针三次贝塞尔轮廓（与 `turn` 模块共享唯一几何来源）。
pub(super) struct TorsoCubics {
    pub(super) start: [f32; 2],
    pub(super) segs: [([f32; 2], [f32; 2], [f32; 2]); 4],
}

pub(super) fn torso_envelope_cubics(rig: &RigPose) -> TorsoCubics {
    let p = rig.pelvis;
    let c = rig.chest;
    let back_y = rig.torso_back_arch;
    let belly_y = rig.torso_belly_drop;
    let stand_w = (1.0 - rig.sit_blend - rig.lie_blend).clamp(0.0, 1.0);

    let rump_x = p[0] - 16.0 - 4.0 * rig.lie_blend - 2.0 * rig.sit_blend;
    let rump_y = p[1] + 2.0 * rig.sit_blend;
    let chest_x = c[0] + 22.0 + 6.0 * rig.sit_blend + 6.0 * rig.lie_blend;
    let chest_y = c[1] + 10.0 + 10.0 * rig.sit_blend + 10.0 * rig.lie_blend;
    let arch_hollow = ((126.0 - belly_y) * 0.48 * stand_w).clamp(0.0, 11.0);

    TorsoCubics {
        start: [rump_x, rump_y],
        segs: [
            // 臀部顺滑向上到背脊
            (
                [
                    rump_x - 3.0 * stand_w - 2.0 * rig.sit_blend,
                    (rump_y + back_y) * 0.5 - 8.0,
                ],
                [(rump_x + c[0]) * 0.5 - 6.0 * rig.sit_blend, back_y - 2.0],
                [(p[0] + c[0]) * 0.5 + 8.0 * rig.sit_blend, back_y],
            ),
            // 肩颈与饱满胸口
            (
                [c[0] + 10.0, back_y + 2.0],
                [chest_x + 3.0, c[1] - 6.0 + 10.0 * rig.lie_blend],
                [chest_x, chest_y],
            ),
            // 腹部/底座下沿收弧回后臀（高拱背站姿时向上收腹呈倒 U 弧）
            (
                [chest_x + 2.0 * rig.sit_blend, belly_y],
                [(rump_x + chest_x) * 0.5 + 8.0, belly_y - arch_hollow],
                [(rump_x + chest_x) * 0.5 - 6.0, belly_y - arch_hollow * 0.85],
            ),
            (
                [rump_x + 6.0, belly_y + 1.0],
                [rump_x, rump_y + (belly_y - rump_y) * 0.65],
                [rump_x, rump_y],
            ),
        ],
    }
}

pub(super) fn torso_envelope_path(rig: &RigPose) -> Option<Path> {
    let cubics = torso_envelope_cubics(rig);
    let mut pb = PathBuilder::new();
    pb.move_to(cubics.start[0], cubics.start[1]);
    for (c1, c2, end) in cubics.segs {
        pb.cubic_to(c1[0], c1[1], c2[0], c2[1], end[0], end[1]);
    }
    pb.close();
    pb.finish()
}

/// 把两段式关节骨骼（hip -> knee -> paw）包成粗细渐变、末端圆润的有机猫腿路径。
/// 当后腿高举成“天线”时，雕刻出饱满毛茸大腿 -> 流畅膝弯 -> 纤细脚踝 -> 微膨大圆爪的真实猫腿比例。
pub(super) fn leg_capsule_path(leg: &LegRig) -> Option<Path> {
    let h = leg.hip;
    let k = leg.knee;
    let p = leg.paw;
    let (nx1, ny1) = perp_unit(h, k);
    let (nx2, ny2) = perp_unit(k, p);
    let (nmx, nmy) = norm2(nx1 + nx2, ny1 + ny2);
    let (dx, dy) = norm2(p[0] - k[0], p[1] - k[1]);

    // 高举天线腿：宽厚大腿根 -> 收窄小腿 -> 纤细脚踝 -> 饱满微张白爪
    if leg.pad_vis > 0.15 && (h[1] - p[1]) > 40.0 {
        let r_hip = 19.0;
        let r_knee = 10.8;
        let r_ankle = 6.4;
        let r_paw = 10.2 + 1.0 * leg.paw_spread;
        let ankle = [k[0] + (p[0] - k[0]) * 0.70, k[1] + (p[1] - k[1]) * 0.70];
        let tip_ext = r_paw * 1.25;

        let mut pb = PathBuilder::new();
        pb.move_to(h[0] + nx1 * r_hip, h[1] + ny1 * r_hip);
        pb.cubic_to(
            h[0] + (k[0] - h[0]) * 0.45 + nx1 * (r_hip * 0.92),
            h[1] + (k[1] - h[1]) * 0.45 + ny1 * (r_hip * 0.92),
            k[0] + nmx * r_knee,
            k[1] + nmy * r_knee,
            ankle[0] + nx2 * r_ankle,
            ankle[1] + ny2 * r_ankle,
        );
        pb.quad_to(
            ankle[0] + (p[0] - ankle[0]) * 0.5 + nx2 * (r_paw * 0.92),
            ankle[1] + (p[1] - ankle[1]) * 0.5 + ny2 * (r_paw * 0.92),
            p[0] + nx2 * r_paw,
            p[1] + ny2 * r_paw,
        );
        pb.cubic_to(
            p[0] + nx2 * (r_paw * 0.95) + dx * tip_ext,
            p[1] + ny2 * (r_paw * 0.95) + dy * tip_ext,
            p[0] - nx2 * (r_paw * 0.95) + dx * tip_ext,
            p[1] - ny2 * (r_paw * 0.95) + dy * tip_ext,
            p[0] - nx2 * r_paw,
            p[1] - ny2 * r_paw,
        );
        pb.quad_to(
            ankle[0] + (p[0] - ankle[0]) * 0.5 - nx2 * (r_paw * 0.92),
            ankle[1] + (p[1] - ankle[1]) * 0.5 - ny2 * (r_paw * 0.92),
            ankle[0] - nx2 * r_ankle,
            ankle[1] - ny2 * r_ankle,
        );
        pb.cubic_to(
            k[0] - nmx * r_knee,
            k[1] - nmy * r_knee,
            h[0] + (k[0] - h[0]) * 0.45 - nx1 * (r_hip * 0.92),
            h[1] + (k[1] - h[1]) * 0.45 - ny1 * (r_hip * 0.92),
            h[0] - nx1 * r_hip,
            h[1] - ny1 * r_hip,
        );
        pb.quad_to(
            h[0] - dx * (r_hip * 0.5),
            h[1] - dy * (r_hip * 0.5),
            h[0] + nx1 * r_hip,
            h[1] + ny1 * r_hip,
        );
        pb.close();
        return pb.finish();
    }

    let (hx, hy) = norm2(k[0] - h[0], k[1] - h[1]);
    let r_hip = leg.width * 0.56;
    let r_knee = leg.width * 0.47;
    let r_paw = leg.width * (0.45 + 0.08 * leg.paw_spread);
    let tip_ext = r_paw * 0.65;
    let hip_ext = r_hip * 0.72;

    let mut pb = PathBuilder::new();
    // 从大腿根一侧出发
    pb.move_to(h[0] + nx1 * r_hip, h[1] + ny1 * r_hip);
    // 经膝盖外侧到爪子一侧
    pb.quad_to(
        k[0] + nmx * r_knee,
        k[1] + nmy * r_knee,
        p[0] + nx2 * r_paw,
        p[1] + ny2 * r_paw,
    );
    // 圆润爪尖端帽
    pb.cubic_to(
        p[0] + nx2 * r_paw + dx * tip_ext,
        p[1] + ny2 * r_paw + dy * tip_ext,
        p[0] - nx2 * r_paw + dx * tip_ext,
        p[1] - ny2 * r_paw + dy * tip_ext,
        p[0] - nx2 * r_paw,
        p[1] - ny2 * r_paw,
    );
    // 经膝盖内侧回到大腿根另一侧
    pb.quad_to(
        k[0] - nmx * r_knee,
        k[1] - nmy * r_knee,
        h[0] - nx1 * r_hip,
        h[1] - ny1 * r_hip,
    );
    // 沿上臂骨方向做圆润肩/髋端帽，避免折角穿帮
    pb.cubic_to(
        h[0] - nx1 * r_hip - hx * hip_ext,
        h[1] - ny1 * r_hip - hy * hip_ext,
        h[0] + nx1 * r_hip - hx * hip_ext,
        h[1] + ny1 * r_hip - hy * hip_ext,
        h[0] + nx1 * r_hip,
        h[1] + ny1 * r_hip,
    );
    pb.close();
    pb.finish()
}

pub(super) fn perp_unit(a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let (ux, uy) = norm2(b[0] - a[0], b[1] - a[1]);
    (-uy, ux)
}

pub(super) fn norm2(x: f32, y: f32) -> (f32, f32) {
    let len = (x * x + y * y).sqrt();
    if len > 1e-4 {
        (x / len, y / len)
    } else {
        (0.0, -1.0)
    }
}

pub(super) fn draw_torso_markings(
    cv: &mut Canvas,
    rig: &RigPose,
    torso: &Path,
    look: &Look,
    body_t: Transform,
) {
    let cx = (rig.pelvis[0] + rig.chest[0]) * 0.5 + 12.0 * rig.sit_blend;
    let cy = (rig.pelvis[1] + rig.torso_belly_drop) * 0.5;
    let belly = canvas::oval(
        cx - 26.0,
        cy - 16.0 - 8.0 * rig.sit_blend,
        cx + 32.0,
        rig.torso_belly_drop + 4.0,
    );
    cv.clipped(torso, body_t, |layer| {
        if let Some(belly) = &belly {
            layer.fill(belly, look.cream, Transform::identity());
        }
        let start_x = rig.pelvis[0] - 2.0;
        for i in 0..3 {
            let x = start_x + i as f32 * 16.0;
            let y0 = rig.torso_back_arch - 3.0;
            let mut sb = PathBuilder::new();
            sb.move_to(x, y0);
            sb.quad_to(x + 3.5, y0 + 13.0, x - 2.0, y0 + 25.0);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 6.0, Transform::identity());
            }
        }
    });
}

/// 远侧两条腿（前远=1, 后远=3），坐姿或趴姿时两条远侧腿收在躯干内不再额外画，拎起悬空时全部画出。
pub(super) fn draw_far_legs_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
) -> Option<()> {
    let indices: &[usize] = if rig.dangle <= 0.15 && (rig.sit_blend > 0.6 || rig.lie_blend > 0.6) {
        &[]
    } else {
        &[1, 3]
    };
    for &i in indices {
        let leg = &rig.legs[i];
        let path = leg_capsule_path(leg)?;
        cv.outlined(&path, look.far, look.outline, LINE, body_t);
        if let Some(mitten) = canvas::oval(
            leg.paw[0] - 5.5,
            leg.paw[1] - 7.5,
            leg.paw[0] + 5.5,
            leg.paw[1] + 0.5,
        ) {
            cv.fill(&mitten, look.cream, body_t);
        }
    }
    Some(())
}

/// 高举后腿的大腿橘猫虎斑（裁在腿轮廓内），增强立体与蓬松毛感。
pub(super) fn draw_raised_thigh_stripes(
    cv: &mut Canvas,
    leg: &LegRig,
    leg_path: &Path,
    look: &Look,
    body_t: Transform,
) {
    let h = leg.hip;
    let k = leg.knee;
    let (nx, ny) = perp_unit(h, k);
    cv.clipped(leg_path, body_t, |layer| {
        for frac in [0.22, 0.44, 0.66, 0.88] {
            let cx = h[0] + (k[0] - h[0]) * frac;
            let cy = h[1] + (k[1] - h[1]) * frac;
            let span = 18.0 - frac * 6.0;
            let mut sb = PathBuilder::new();
            sb.move_to(cx - nx * span, cy - ny * span);
            sb.quad_to(cx + 1.5, cy - 2.5, cx + nx * span, cy + ny * span);
            if let Some(stripe) = sb.finish() {
                layer.stroke(&stripe, look.stripe, 3.6, Transform::identity());
            }
        }
    });
}

/// 爪尖细节：奶油色白袜 + 趾缝；若脚掌朝向镜头（高举天线腿或摊在地的另一只后爪），
/// 画出饱满粉色掌心肉垫与四颗圆润小肉球。
pub(super) fn draw_articulated_paw(cv: &mut Canvas, leg: &LegRig, look: &Look, t: Transform) {
    let p = leg.paw;
    let (ux, uy) = norm2(p[0] - leg.knee[0], p[1] - leg.knee[1]);
    let (nx, ny) = (-uy, ux);

    if leg.pad_vis > 0.15 {
        // 脚掌朝向镜头：奶油色毛绒白爪严丝合缝收在描边内，再画粉色大肉垫 + 4 颗圆肉球
        let raised = (leg.hip[1] - p[1]) > 40.0;
        let r = if raised {
            7.8 + 0.5 * leg.paw_spread
        } else {
            leg.width * 0.36
        };
        let cx = p[0] + ux * (if raised { 0.6 } else { -0.8 });
        let cy = p[1] + uy * (if raised { 0.6 } else { -0.8 });
        if let Some(mitten) = canvas::oval(cx - r, cy - r * 0.96, cx + r, cy + r * 0.92) {
            cv.fill(&mitten, look.cream, t);
        }

        let alpha = (leg.pad_vis * 250.0).clamp(0.0, 255.0) as u8;
        let pad_color = with_alpha(look.pink, alpha);
        let pad_hi = Color::from_rgba8(255, 226, 224, (alpha as f32 * 0.6) as u8);
        let scale = if raised { 0.92 } else { 0.68 };

        // 掌心大肉垫
        let mx = cx - ux * (1.2 * scale);
        let my = cy - uy * (1.2 * scale);
        if let Some(main_pad) = canvas::oval(
            mx - 3.8 * scale,
            my - 3.0 * scale,
            mx + 3.8 * scale,
            my + 3.2 * scale,
        ) {
            cv.fill(&main_pad, pad_color, t);
        }
        if let Some(hi) = PathBuilder::from_circle(mx - 1.0 * scale, my - 0.8 * scale, 1.0 * scale)
        {
            cv.fill(&hi, pad_hi, t);
        }

        // 四颗扇形排列的粉色小肉球（沿爪尖方向展开）
        let beans = [
            (-4.6, 1.8, 1.45),
            (-1.6, 4.0, 1.65),
            (1.6, 4.0, 1.65),
            (4.6, 1.8, 1.45),
        ];
        for (lat, fwd, br) in beans {
            let bx = cx + nx * (lat * scale) + ux * (fwd * scale);
            let by = cy + ny * (lat * scale) + uy * (fwd * scale);
            if let Some(bean) = PathBuilder::from_circle(bx, by, br * scale) {
                cv.fill(&bean, pad_color, t);
            }
        }
        return;
    }

    let spread = leg.paw_spread;
    let r = leg.width * (0.38 + 0.14 * spread);
    if let Some(mitten) = canvas::oval(p[0] - r, p[1] - r * 0.9, p[0] + r, p[1] + r * 0.72) {
        cv.fill(&mitten, look.cream, t);
    }
    let mut toes = PathBuilder::new();
    let dx = 2.6 + 2.1 * spread;
    let splay = if spread > 0.72 { 1.6 } else { 0.0 };
    let sides: &[f32] = if spread > 0.72 {
        &[-1.0, 0.0, 1.0]
    } else {
        &[-1.0, 1.0]
    };
    for &side in sides {
        let bx = p[0] + nx * side * dx;
        let by = p[1] + ny * side * dx;
        toes.move_to(bx - ux * 3.0, by - uy * 3.0);
        toes.line_to(
            bx + ux * 2.4 + nx * side * splay,
            by + uy * 2.4 + ny * side * splay,
        );
    }
    if let Some(toes) = toes.finish() {
        cv.stroke(&toes, look.outline, 1.35, t);
    }
}

/// 在三次贝塞尔尾巴曲线上采样位置与单位法线。
pub(super) fn sample_cubic_tail(t: &[[f32; 2]; 4], u: f32) -> ([f32; 2], (f32, f32)) {
    let m = 1.0 - u;
    let m2 = m * m;
    let u2 = u * u;
    let x = m2 * m * t[0][0] + 3.0 * m2 * u * t[1][0] + 3.0 * m * u2 * t[2][0] + u2 * u * t[3][0];
    let y = m2 * m * t[0][1] + 3.0 * m2 * u * t[1][1] + 3.0 * m * u2 * t[2][1] + u2 * u * t[3][1];
    let dx = 3.0 * m2 * (t[1][0] - t[0][0])
        + 6.0 * m * u * (t[2][0] - t[1][0])
        + 3.0 * u2 * (t[3][0] - t[2][0]);
    let dy = 3.0 * m2 * (t[1][1] - t[0][1])
        + 6.0 * m * u * (t[2][1] - t[1][1])
        + 3.0 * u2 * (t[3][1] - t[2][1]);
    let (tx, ty) = norm2(dx, dy);
    ([x, y], (-ty, tx))
}

/// 四节点蓬松尾巴：外轮廓描边 + 主毛色 + 尾梢深色虎斑；炸毛时变成蓬松炸刺的瓶刷尾。
pub(super) fn draw_tail_rig(
    cv: &mut Canvas,
    rig: &RigPose,
    look: &Look,
    body_t: Transform,
) -> Option<()> {
    let t = rig.tail;
    let mut tb = PathBuilder::new();
    tb.move_to(t[0][0], t[0][1]);
    tb.cubic_to(t[1][0], t[1][1], t[2][0], t[2][1], t[3][0], t[3][1]);
    let tail = tb.finish()?;
    let width = 11.8 + rig.fur_puff * 5.2;

    // 炸毛瓶刷尾毛刺：沿真实贝塞尔曲线采样，先描外轮廓再与尾身无缝融合，绝不浮空穿帮
    let mut tail_spikes: Vec<Path> = Vec::new();
    let mut spike_alpha = 0u8;
    if rig.fur_puff > 0.50 {
        let u_puff = ((rig.fur_puff - 0.50) / 0.50).clamp(0.0, 1.0);
        let spike_amp = u_puff * u_puff * (3.0 - 2.0 * u_puff);
        let fade = (spike_amp * 3.0).clamp(0.0, 1.0);
        if fade > 0.01 {
            spike_alpha = (255.0 * fade) as u8;
            let edge_col = with_alpha(look.outline, spike_alpha);
            for (idx, u) in [0.28f32, 0.50, 0.72, 0.90].into_iter().enumerate() {
                let (pt, (nx, ny)) = sample_cubic_tail(&t, u);
                let (tx, ty) = (ny, -nx);
                let reach = width * 0.48 + (7.5 + (idx % 2) as f32 * 2.0) * spike_amp;
                for side in [-1.0f32, 1.0] {
                    let mut sb = PathBuilder::new();
                    sb.move_to(pt[0] - tx * 4.5, pt[1] - ty * 4.5);
                    sb.line_to(
                        pt[0] + nx * side * reach - tx * 2.0,
                        pt[1] + ny * side * reach - ty * 2.0,
                    );
                    sb.line_to(pt[0] + tx * 4.5, pt[1] + ty * 4.5);
                    sb.close();
                    if let Some(sp) = sb.finish() {
                        cv.stroke(&sp, edge_col, LINE * 1.4, body_t);
                        tail_spikes.push(sp);
                    }
                }
            }
        }
    }

    cv.stroke(&tail, look.outline, width + 5.6, body_t);
    let spike_fur = with_alpha(look.fur, spike_alpha);
    for sp in &tail_spikes {
        cv.fill(sp, spike_fur, body_t);
    }
    cv.stroke(&tail, look.fur, width, body_t);

    let mut tip = PathBuilder::new();
    let (mx, my) = ((t[2][0] + t[3][0]) * 0.5, (t[2][1] + t[3][1]) * 0.5);
    tip.move_to(mx, my);
    tip.line_to(t[3][0], t[3][1]);
    if let Some(tip) = tip.finish() {
        cv.stroke(&tip, look.stripe, width - 0.3, body_t);
    }
    Some(())
}
