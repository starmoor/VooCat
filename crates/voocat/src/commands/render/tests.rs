//! headless 渲染命令单元测试：诊断 JSON、探头裁剪与参数校验。

use super::*;

const OPT_KEYS: &[&str] = &[
    "out",
    "scale",
    "pose",
    "say",
    "bubble-kind",
    "prop",
    "frames",
    "t",
    "name",
    "occluder",
    "peek-clip",
    "breed",
    "accessory",
    "age-months",
    "weight",
];

fn opts(args: &[&str]) -> Opts {
    Opts::parse(args, OPT_KEYS, &[]).unwrap()
}

#[test]
fn render_json_reports_diagnostics_and_bubble_overlap() {
    let mut frame = Frame::empty(10, 8);
    frame.rgba[(2 * 10 + 1) * 4 + 3] = 255;
    frame.rgba[(5 * 10 + 9) * 4 + 3] = 255;
    let v = render_json(
        std::path::Path::new("out.png"),
        frame.width,
        frame.height,
        frame.diagnostics(),
        Some(bubble_overlaps_cat(Some((96.0, CAT_TOP + 2.0)))),
    );
    assert_eq!(v["ok"], true);
    assert_eq!(v["opaque_bounds"], json!([1, 2, 9, 5]));
    assert_eq!(v["is_clipped"], true);
    assert_eq!(v["bubble_overlap"], true);
    assert!(!bubble_overlaps_cat(Some((96.0, CAT_TOP))));
}

#[test]
fn headless_peek_clip_and_fixed_shadow_and_strip() {
    let (plain, _) = render_cat(
        &opts(&["--pose", "window-peek", "--occluder", "0,0,1,1"]),
        1.0,
    )
    .unwrap();
    let (clipped, _) = render_cat(&opts(&["--peek-clip", "right"]), 1.0).unwrap();
    assert_eq!((clipped.width, clipped.height), (192, 288));
    let cut = PEEK_CUT_X as usize;
    // 被窗遮挡的左侧猫身区域应全部清零。
    for y in (CAT_TOP as usize)..288 {
        for x in 0..cut {
            assert_eq!(clipped.rgba[(y * 192 + x) * 4 + 3], 0);
        }
    }
    // 右侧探出的头部应保持与未裁剪一致且非空。
    let mut exposed = 0usize;
    for y in (CAT_TOP as usize)..220 {
        for x in cut..192 {
            let i = (y * 192 + x) * 4;
            assert_eq!(&clipped.rgba[i..i + 4], &plain.rgba[i..i + 4]);
            if clipped.rgba[i + 3] > 0 {
                exposed += 1;
            }
        }
    }
    assert!(exposed > 100, "探头露出像素过少：{exposed}");

    // 固定暗影剪影在被遮挡躯干处应呈半透明暗色。
    let (shadowed, _) = render_cat(&opts(&["--peek-clip", "right:shadow"]), 1.0).unwrap();
    let mut shaded = 0usize;
    for y in (CAT_TOP as usize)..288 {
        for x in 0..cut {
            let a = shadowed.rgba[(y * 192 + x) * 4 + 3];
            if a > 0 {
                assert!(a < 120, "固定穿窗阴影 alpha 过高：{a}");
                shaded += 1;
            }
        }
    }
    assert!(shaded > 100, "固定穿窗阴影像素过少：{shaded}");

    // 多帧条带应输出 4 倍宽度。
    let (strip, _) = render_cat(&opts(&["--pose", "walk", "--frames", "4"]), 1.0).unwrap();
    assert_eq!((strip.width, strip.height), (192 * 4, 192));
}

#[test]
fn peek_clip_and_occluder_validate_usage() {
    assert!(render_cat(&opts(&["--peek-clip", "up"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--occluder", "1,2,3"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--occluder", "0,0,0,10"]), 1.0).is_err());
    assert!(
        render_cat(
            &opts(&["--peek-clip", "left", "--occluder", "0,0,10,10"]),
            1.0
        )
        .is_err()
    );
    assert!(
        render_cat(
            &opts(&["--pose", "walk", "--frames", "4", "--t", "0.2"]),
            1.0
        )
        .is_err()
    );
    assert!(render_cat(&opts(&["--breed", "alien"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--age-months", "1"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--weight", "150"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--bubble-kind", "ack"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--say", "喵", "--bubble-kind", "loud"]), 1.0).is_err());
    assert!(render_cat(&opts(&["--accessory", "crown"]), 1.0).is_err());
    let (calico, _) = render_cat(&opts(&["--breed", "calico", "--weight", "90"]), 1.0).unwrap();
    let (base, _) = render_cat(&opts(&[]), 1.0).unwrap();
    assert_ne!(calico.rgba, base.rgba);
    for acc in ["bowtie", "scarf", "straw-hat", "star-clip"] {
        let (with_acc, _) = render_cat(&opts(&["--pose", "sit", "--accessory", acc]), 1.0).unwrap();
        let diag = with_acc.diagnostics();
        assert!(!diag.empty && !diag.is_clipped, "{acc} 渲染异常：{diag:?}");
        assert_ne!(with_acc.rgba, base.rgba, "{acc} 应产生可见变化");
    }
    let (none_acc, _) = render_cat(&opts(&["--accessory", "none"]), 1.0).unwrap();
    assert_eq!(none_acc.rgba, base.rgba);
}
