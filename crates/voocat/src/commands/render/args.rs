//! `voocat render` 命令行参数解析与校验：遮挡矩形、帧数、气泡档位、品种、体格与范围数值。

use std::io;

use whisker_core::{
    behavior::{OccluderStyle, PEEK_CUT_X, WindowOccluder},
    geom::Rect,
    pose::{CAT_TOP, SCENE_SIZE},
    rig::{DEFAULT_WEIGHT, Physique},
    stats::{BREEDS, Breed, DEFAULT_AGE_MONTHS, MAX_AGE_MONTHS, MIN_AGE_MONTHS},
};
use whisker_render::{
    bubble::BubbleKind,
    cat::{ACCESSORIES, AccessorySet, Look},
};

use crate::cli::Opts;

pub(super) fn bad_input(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.into())
}

pub(super) fn parse_occluders(opts: &Opts, scale: f32) -> io::Result<(Vec<WindowOccluder>, bool)> {
    let occ_raw = opts.get("occluder");
    let peek_raw = opts.get("peek-clip");
    if occ_raw.is_some() && peek_raw.is_some() {
        return Err(bad_input("--occluder 与 --peek-clip 不能同时指定"));
    }
    let px = |v: f32| (v * scale).round() as i32;
    if let Some(raw) = peek_raw {
        let (side, style) = split_style(raw, "--peek-clip")?;
        let y = px(CAT_TOP);
        let h = px(SCENE_SIZE.1 - CAT_TOP);
        let (rect, flip) = match side {
            "right" => (Rect::new(0, y, px(PEEK_CUT_X), h), false),
            "left" => {
                let x = px(SCENE_SIZE.0 - PEEK_CUT_X);
                (Rect::new(x, y, px(PEEK_CUT_X), h), true)
            }
            other => {
                return Err(bad_input(format!(
                    "--peek-clip 方向不对：{other}，可用 left 或 right（可附 :hide 或 :shadow）"
                )));
            }
        };
        return Ok((vec![WindowOccluder { rect, style }], flip));
    }
    let Some(raw) = occ_raw else {
        return Ok((Vec::new(), false));
    };
    let (coords, style) = split_style(raw, "--occluder")?;
    let parts: Vec<&str> = coords.split(',').collect();
    if parts.len() != 4 {
        return Err(bad_input(
            "--occluder 格式为 x,y,w,h[:hide|shadow]（逻辑像素，基于 192×288 整窗）",
        ));
    }
    let mut vals = [0.0f32; 4];
    for (slot, part) in vals.iter_mut().zip(parts) {
        let v = part
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| bad_input(format!("--occluder 坐标非法：{part}")))?;
        *slot = v;
    }
    if vals[2] <= 0.0 || vals[3] <= 0.0 {
        return Err(bad_input("--occluder 的宽和高必须大于 0"));
    }
    let rect = Rect::new(px(vals[0]), px(vals[1]), px(vals[2]), px(vals[3]));
    Ok((vec![WindowOccluder { rect, style }], false))
}

fn split_style<'a>(raw: &'a str, flag: &str) -> io::Result<(&'a str, OccluderStyle)> {
    match raw.split_once(':') {
        None => Ok((raw.trim(), OccluderStyle::Hide)),
        Some((head, "hide")) => Ok((head.trim(), OccluderStyle::Hide)),
        Some((head, "shadow")) => Ok((head.trim(), OccluderStyle::Shadow)),
        Some((_, other)) => Err(bad_input(format!(
            "{flag} 样式不对：{other}，可用 hide 或 shadow"
        ))),
    }
}

pub(super) fn parse_frames(opts: &Opts, default: u32) -> io::Result<u32> {
    match opts.get("frames") {
        Some(n) => n
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=12).contains(n))
            .ok_or_else(|| bad_input("--frames 要是 1 到 12 的整数")),
        None => Ok(default),
    }
}

pub(super) fn parse_unit(raw: &str, what: &str) -> io::Result<f32> {
    raw.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .ok_or_else(|| bad_input(format!("{what} 要是 0 到 1 之间的数")))
}

pub(super) fn parse_bubble_kind(opts: &Opts, has_speech: bool) -> io::Result<BubbleKind> {
    let Some(raw) = opts.get("bubble-kind") else {
        return Ok(BubbleKind::Passive);
    };
    if !has_speech {
        return Err(bad_input("--bubble-kind 需要配合 --say 使用"));
    }
    BubbleKind::parse(raw)
        .ok_or_else(|| bad_input(format!("未知气泡档位 {raw}，可用：passive interactive ack")))
}

pub(super) fn parse_breed_look(opts: &Opts) -> io::Result<Look> {
    let look = match opts.get("breed") {
        None => Look::orange(),
        Some(raw) => Breed::parse(raw).map(Look::from_breed).ok_or_else(|| {
            let names: Vec<&str> = BREEDS.iter().map(|b| b.as_str()).collect();
            bad_input(format!("未知品种 {raw}，可用：{}", names.join(" ")))
        })?,
    };
    let accessories = match opts.get("accessory") {
        None => AccessorySet::EMPTY,
        Some(raw) => AccessorySet::parse_csv(raw).map_err(|bad| {
            let names: Vec<&str> = ACCESSORIES.iter().map(|a| a.as_str()).collect();
            bad_input(format!(
                "未知配饰 {bad}，可用（支持逗号混搭）：{}",
                names.join(" ")
            ))
        })?,
    };
    Ok(look.with_accessories(accessories))
}

pub(super) fn parse_physique(opts: &Opts) -> io::Result<Physique> {
    let age = match opts.get("age-months") {
        None => DEFAULT_AGE_MONTHS,
        Some(raw) => raw
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && (MIN_AGE_MONTHS..=MAX_AGE_MONTHS).contains(v))
            .ok_or_else(|| {
                bad_input(format!(
                    "--age-months 要是 {MIN_AGE_MONTHS} 到 {MAX_AGE_MONTHS} 之间的数"
                ))
            })?,
    };
    let weight = match opts.get("weight") {
        None => DEFAULT_WEIGHT,
        Some(raw) => raw
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
            .ok_or_else(|| bad_input("--weight 要是 0 到 100 之间的数"))?,
    };
    let muscle = match opts.get("muscle") {
        None => whisker_core::stats::Needs::default().muscle,
        Some(raw) => raw
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
            .ok_or_else(|| bad_input("--muscle 要是 0 到 100 之间的数"))?,
    };
    Ok(Physique::from_body(age, weight, muscle))
}

pub(super) fn parse_nonneg(raw: &str, what: &str) -> io::Result<f32> {
    raw.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 60.0)
        .ok_or_else(|| bad_input(format!("{what} 要是 0 到 60 之间的数")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_opts(args: &[&str]) -> Opts {
        Opts::parse(args, &["age-months", "weight", "muscle"], &[]).unwrap()
    }

    #[test]
    fn parse_physique_defaults_to_identity_and_parses_muscle_range() {
        let def = parse_physique(&parse_opts(&[])).unwrap();
        assert_eq!(def, Physique::IDENTITY);

        let low = parse_physique(&parse_opts(&["--muscle", "0"])).unwrap();
        assert_eq!(
            low,
            Physique::from_body(DEFAULT_AGE_MONTHS, DEFAULT_WEIGHT, 0.0)
        );
        assert!(low.limb_thickness < 1.0);

        let high = parse_physique(&parse_opts(&["--muscle", "95"])).unwrap();
        assert_eq!(
            high,
            Physique::from_body(DEFAULT_AGE_MONTHS, DEFAULT_WEIGHT, 95.0)
        );
        assert!(high.muscle_tone > 0.8);
        assert!(high.shoulder_width > 1.1);

        let combo = parse_physique(&parse_opts(&[
            "--age-months",
            "24",
            "--weight",
            "20",
            "--muscle",
            "90",
        ]))
        .unwrap();
        assert_eq!(combo, Physique::from_body(24.0, 20.0, 90.0));
    }

    #[test]
    fn parse_physique_rejects_out_of_range_and_non_finite_muscle() {
        for bad in ["-0.1", "100.1", "NaN", "inf", "-inf", "abc"] {
            let err = parse_physique(&parse_opts(&["--muscle", bad])).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
            assert!(err.to_string().contains("--muscle"), "bad={bad}: {err}");
        }
    }
}
