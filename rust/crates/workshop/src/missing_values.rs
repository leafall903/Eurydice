//! Implementations for Workshop values added after the core evaluator.

use std::ops::Range;

use crate::{
    ast::WorkshopExpr,
    parser::expr_as_label,
    values::{MAX_STRING_BYTES, cut_to_bytes},
    vm::{EvalContext, MAX_ARRAY_LEN, WorkshopValue, WorkshopVm},
    world::WorkshopSightBarriers,
};

impl WorkshopVm {
    pub(crate) fn eval_missing_call(
        &mut self,
        name: &str,
        args: &[WorkshopExpr],
        ctx: &EvalContext<'_>,
    ) -> WorkshopValue {
        let value = |vm: &mut Self, i: usize| {
            args.get(i)
                .map_or(WorkshopValue::Null, |e| vm.eval_expr(e, ctx))
        };
        match name {
            "update every frame" => value(self, 0),
            "max" | "min" => {
                let (a, b) = (value(self, 0).as_f64(), value(self, 1).as_f64());
                WorkshopValue::Number(if name == "max" { a.max(b) } else { a.min(b) })
            }
            "nearest walkable position" => {
                let near = match value(self, 0) {
                    WorkshopValue::Vector(position) => Some(position),
                    other => other
                        .as_entity()
                        .and_then(|entity| ctx.world.player(entity))
                        .map(|player| player.position),
                };
                near.and_then(|position| ctx.world.ground.nearest(position))
                    .map_or(WorkshopValue::Null, WorkshopValue::Vector)
            }
            "is in line of sight" => {
                // A player stands for its eyes, and names the side whose enemies are meant.
                let end = |value: WorkshopValue| match value {
                    WorkshopValue::Vector(point) => Some((point, None)),
                    other => other
                        .as_entity()
                        .and_then(|entity| ctx.world.player(entity))
                        .map(|player| (player.eye_position, Some(player.team))),
                };
                let (from, to) = (end(value(self, 0)), end(value(self, 1)));
                let rule = args.get(2).map(expr_as_label).unwrap_or_default();
                let (Some((from, side)), Some((to, _))) = (from, to) else {
                    return WorkshopValue::Bool(false);
                };
                let barriers = match rule.to_ascii_lowercase().as_str() {
                    "all barriers block los" => WorkshopSightBarriers::All,
                    "enemy barriers block los" => {
                        let own = || ctx.event_player.and_then(|p| ctx.world.player(p));
                        WorkshopSightBarriers::EnemiesOf(side.or_else(|| own().map(|p| p.team)))
                    }
                    _ => WorkshopSightBarriers::Ignore,
                };
                WorkshopValue::Bool(ctx.world.sight.clear(from, to, barriers))
            }
            "if-then-else" | "if then else" => {
                if value(self, 0).as_bool() {
                    value(self, 1)
                } else {
                    value(self, 2)
                }
            }
            "workshop setting toggle"
            | "workshop setting integer"
            | "workshop setting real"
            | "workshop setting combo" => {
                let category = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_display_string())
                    .unwrap_or_default();
                let setting = args
                    .get(1)
                    .map(|e| self.eval_expr(e, ctx).as_display_string())
                    .unwrap_or_default();
                let key = format!("{category}/{setting}").to_ascii_lowercase();
                let mut default = value(self, 2).as_f64();
                let (min_index, max_index) =
                    if name == "workshop setting integer" || name == "workshop setting real" {
                        (Some(3), Some(4))
                    } else {
                        (None, None)
                    };
                let low = min_index.map(|i| value(self, i).as_f64());
                let high = max_index.map(|i| value(self, i).as_f64());
                if name == "workshop setting integer" {
                    default = default.round();
                }
                let n = self.setting_overrides.get(&key).copied().unwrap_or(default);
                let n = match (low, high) {
                    (Some(a), Some(b)) => n.clamp(a.min(b), a.max(b)),
                    _ => n,
                };
                if name == "workshop setting toggle" {
                    WorkshopValue::Bool(n != 0.0)
                } else {
                    WorkshopValue::Number(if name == "workshop setting integer" {
                        n.round()
                    } else {
                        n
                    })
                }
            }
            "color" => WorkshopValue::String(
                args.first()
                    .map(|e| self.eval_expr(e, ctx).as_display_string())
                    .unwrap_or_default(),
            ),
            "custom color" => WorkshopValue::Color(pack_rgba(
                value(self, 0).as_f64(),
                value(self, 1).as_f64(),
                value(self, 2).as_f64(),
                value(self, 3).as_f64(),
            )),
            "map" => WorkshopValue::String(
                args.first()
                    .map(|e| self.eval_expr(e, ctx).as_display_string())
                    .unwrap_or_default(),
            ),
            "throttle of" => {
                self.eval_player(args.first(), ctx)
                    .map_or(WorkshopValue::Vector([0.0; 3]), |p| {
                        WorkshopValue::Vector(
                            self.active_throttles
                                .get(&p.entity)
                                .map_or(p.throttle, |t| {
                                    t.cached_direction.map(|axis| axis * t.cached_magnitude)
                                }),
                        )
                    })
            }
            "hero of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Null, |p| {
                    WorkshopValue::String(p.hero_name.clone())
                }),
            "player hero stat" => {
                let hero = value(self, 1).as_display_string();
                let [fired, hit] = self
                    .eval_player(args.first(), ctx)
                    .and_then(|p| {
                        let mut heroes = p.shots.iter();
                        heroes.find(|(name, _)| name.eq_ignore_ascii_case(&hero))
                    })
                    .map_or([0.0; 2], |(_, shots)| shots.map(f64::from));
                let stat = value(self, 2).as_display_string().to_ascii_lowercase();
                WorkshopValue::Number(match stat.as_str() {
                    "shots fired" => fired,
                    "shots hit" => hit,
                    "shots missed" => (fired - hit).max(0.0),
                    "weapon accuracy" if fired > 0.0 => hit * 100.0 / fired,
                    _ => 0.0, // the other statistics are not tracked yet
                })
            }
            "number of heroes" => {
                let hero = value(self, 0).as_display_string();
                let team = args.get(1).map(|e| self.eval_expr(e, ctx));
                let n = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| {
                        p.hero_name.eq_ignore_ascii_case(&hero)
                            && team.as_ref().is_none_or(|v| {
                                crate::values::parse_team_filter(v).is_none_or(|t| t == p.team)
                            })
                    })
                    .count();
                WorkshopValue::Number(n as f64)
            }
            "input binding string" => {
                WorkshopValue::String(default_key(&value(self, 0).as_display_string()))
            }
            "hero icon string" => WorkshopValue::String(value(self, 0).as_display_string()),
            "is in spawn room" => WorkshopValue::Bool(
                self.eval_player(args.first(), ctx)
                    .is_some_and(|player| player.in_spawn_room),
            ),
            "server load average" | "server load peak" => {
                WorkshopValue::Number(self.server_load_value(ctx))
            }
            "string split" => {
                let s = value(self, 0).as_display_string();
                let sep = value(self, 1).as_display_string();
                WorkshopValue::Array(if sep.is_empty() {
                    s.chars()
                        .take(MAX_ARRAY_LEN)
                        .map(|c| WorkshopValue::String(c.to_string()))
                        .collect()
                } else {
                    s.split(&sep)
                        .take(MAX_ARRAY_LEN)
                        .map(|x| WorkshopValue::String(x.to_owned()))
                        .collect()
                })
            }
            "string length"
            | "string contains"
            | "string slice"
            | "string replace"
            | "char in string"
            | "index of string char"
            | "array slice" => {
                let values: Vec<_> = args.iter().map(|arg| self.eval_expr(arg, ctx)).collect();
                text_or_slice(name, &values)
            }
            "event was critical hit" => WorkshopValue::Bool(ctx.critical),
            _ => WorkshopValue::Null,
        }
    }
}

/// Packs `Custom Color(r, g, b, a)` into retail OW1's 32-bit RGBA value (`R` low byte, `A` high
/// byte; matches OpenWatch `customColor` / `expr.Color` in `internal/game/workshop/values.go`).
pub(crate) fn pack_rgba(r: f64, g: f64, b: f64, a: f64) -> u32 {
    let byte = |v: f64| {
        if v.is_finite() {
            v.clamp(0.0, 255.0) as u8
        } else {
            0
        }
    };
    u32::from_le_bytes([byte(r), byte(g), byte(b), byte(a)])
}

pub(crate) fn format_rgba(packed: u32) -> String {
    let [r, g, b, a] = packed.to_le_bytes();
    format!("({r}, {g}, {b}, {a})")
}

/// Text values and `Array Slice`. Positions count letters, not bytes.
fn text_or_slice(name: &str, values: &[WorkshopValue]) -> WorkshopValue {
    let text = WorkshopValue::as_display_string;
    match (name, values) {
        ("string length", [value]) => WorkshopValue::Number(match value {
            WorkshopValue::String(s) => s.chars().count() as f64,
            _ => 0.0,
        }),
        ("string contains", [s, part]) => WorkshopValue::Bool(text(s).contains(&text(part))),
        ("string slice", [s, start, count]) => {
            let s = text(s);
            let range = slice_range(start, count, s.chars().count());
            WorkshopValue::String(s.chars().skip(range.start).take(range.len()).collect())
        }
        ("string replace", [s, from, to]) => {
            WorkshopValue::String(replace_bounded(&text(s), &text(from), &text(to)))
        }
        ("char in string", [s, index]) => {
            let index = index.as_f64();
            let letter = (index >= 0.0)
                .then(|| text(s).chars().nth(index as usize))
                .flatten();
            WorkshopValue::String(letter.map(String::from).unwrap_or_default())
        }
        ("index of string char", [s, letter]) => {
            let found = text(letter)
                .chars()
                .next()
                .and_then(|letter| text(s).chars().position(|c| c == letter));
            WorkshopValue::Number(found.map_or(-1.0, |at| at as f64))
        }
        ("array slice", [array, start, count]) => {
            let items = array.as_array();
            let range = slice_range(start, count, items.len());
            WorkshopValue::Array(items[range].to_vec())
        }
        _ => WorkshopValue::Null,
    }
}

/// The part of `start..start + count` that lies inside `len` items.
fn slice_range(start: &WorkshopValue, count: &WorkshopValue, len: usize) -> Range<usize> {
    let (start, count) = (start.as_f64() as i64, count.as_f64() as i64);
    let inside = |at: i64| usize::try_from(at).unwrap_or(0).min(len);
    let from = inside(start);
    from..inside(start.saturating_add(count)).max(from)
}

/// Replace every `from`, stopping at the text limit instead of building the whole result first.
fn replace_bounded(s: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return s.to_owned();
    }
    let mut out = String::new();
    for (index, part) in s.split(from).enumerate() {
        if index > 0 {
            out.push_str(to);
        }
        out.push_str(part);
        if out.len() > MAX_STRING_BYTES {
            cut_to_bytes(&mut out, MAX_STRING_BYTES);
            break;
        }
    }
    out
}

/// The game's default key; the server does not see the player's own bindings.
fn default_key(button: &str) -> String {
    match button.trim().to_ascii_lowercase().as_str() {
        "primary fire" => "Left Mouse Button",
        "secondary fire" => "Right Mouse Button",
        "ability 1" => "Left Shift",
        "ability 2" => "E",
        "ultimate" => "Q",
        "interact" => "F",
        "jump" => "Space",
        "crouch" => "Left Ctrl",
        "reload" => "R",
        "melee" => "V",
        _ => button,
    }
    .to_owned()
}
