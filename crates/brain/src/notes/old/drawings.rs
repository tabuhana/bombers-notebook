//! The pages of the old scratch pad. Here a page of the notebook is what is drawn on, so each of
//! them becomes one. A drawing there is what was done, step by step, and here it is too.

use serde_json::Value;
use shared::Colour;
use shared::parts::{Pen, Stroke};

use super::kept::{App, Names, Row};

pub const DRAWINGS: &str = "drawings";
/// How big a page was before there were others.
const SHEET: (f64, f64) = (1280.0, 800.0);
/// How hard the pen was pressed, where nothing says so.
const PRESSED: f32 = 0.6;

const LAYERS: &str = "its layers can't be put on one sheet without it looking different";
const UNKNOWN: &str = "something in it can't be read";

pub fn pages(data: &Names, to: &mut App) {
    let pages = data.get("pages").and_then(Value::as_array);
    let pages: &[Value] = pages.map_or(&[], Vec::as_slice);
    for (n, page) in pages.iter().enumerate() {
        let names = page.as_object().cloned().unwrap_or_default();
        let id = names.get("id").and_then(Value::as_str);
        let id = id.map_or_else(|| format!("page-{n}"), Into::into);
        to.puts("page", row(id, names));
    }
    // The very first pad only had strokes, and it is still what is shown while there are no pages.
    let strokes = data.get("strokes").filter(|_| pages.is_empty());
    if let Some(strokes @ Value::Array(_)) = strokes {
        let layer = serde_json::json!({ "ops": strokes });
        let mut names = Names::new();
        names.insert("layers".into(), Value::Array(vec![layer]));
        to.puts("page", row("first".into(), names));
    }
}

fn row(id: String, names: Names) -> Row {
    Row {
        id,
        is_gone: false,
        names,
    }
}

/// All that was done on it, in turn.
pub fn strokes(page: &Row) -> Result<Vec<Stroke>, &'static str> {
    let sheet = (
        page.number("w").unwrap_or(SHEET.0) as f32,
        page.number("h").unwrap_or(SHEET.1) as f32,
    );
    let mut all = Vec::new();
    for layer in page.all("layers") {
        let layer = layer.as_object().ok_or(UNKNOWN)?;
        let steps = layer.get("ops").and_then(Value::as_array).ok_or(UNKNOWN)?;
        if steps.is_empty() {
            continue;
        }
        if layer.get("visible").and_then(Value::as_bool) == Some(false) {
            return Err("some of it is on a layer that is hidden");
        }
        lay(layer, steps, sheet, &mut all)?;
    }
    if all.is_empty() {
        return Err("nothing is drawn on it");
    }
    Ok(all)
}

/// On top of what is there. An eraser or a fill only knew its own layer, so it can only be on the
/// lowest one.
fn lay(
    layer: &Names,
    steps: &[Value],
    sheet: (f32, f32),
    all: &mut Vec<Stroke>,
) -> Result<(), &'static str> {
    let own = replay(steps, sheet)?;
    let is_plain = number(layer, "opacity").unwrap_or(1.0) >= 1.0
        && layer
            .get("blend")
            .is_none_or(|blend| blend.as_str() == Some("normal"));
    let mut own_only = own
        .iter()
        .filter(|one| matches!(one.pen, Pen::Eraser { .. } | Pen::Fill { .. }));
    if !is_plain || (!all.is_empty() && own_only.next().is_some()) {
        return Err(LAYERS);
    }
    all.extend(own);
    Ok(())
}

fn replay(steps: &[Value], sheet: (f32, f32)) -> Result<Vec<Stroke>, &'static str> {
    let mut all: Vec<Stroke> = Vec::new();
    for step in steps {
        let step = step.as_object().ok_or(UNKNOWN)?;
        let kind = step.get("k").and_then(Value::as_str).unwrap_or("pen");
        match kind {
            "clear" => all.clear(),
            "move" => {
                let by = [need(step, "dx")?, need(step, "dy")?];
                if all.iter().any(|one| matches!(one.pen, Pen::Fill { .. })) {
                    return Err("it was moved after something in it was filled");
                }
                for one in &mut all {
                    for point in one.points.chunks_mut(3) {
                        point.iter_mut().zip(by).for_each(|(at, by)| *at += by);
                    }
                }
            }
            "merge" => {
                let steps = step.get("ops").and_then(Value::as_array).ok_or(UNKNOWN)?;
                lay(step, steps, sheet, &mut all)?;
            }
            _ => all.push(stroke(kind, step, sheet)?),
        }
    }
    Ok(all)
}

fn stroke(kind: &str, step: &Names, sheet: (f32, f32)) -> Result<Stroke, &'static str> {
    let is = |name: &str| step.get(name).and_then(Value::as_bool) == Some(true);
    let dabs = |usual: f32| {
        let soft = 1.0 - number(step, "hardness").unwrap_or(usual);
        (soft, number(step, "flow").unwrap_or(1.0))
    };
    let corners = || -> Result<Vec<f32>, &'static str> {
        let at = |name| need(step, name);
        Ok(vec![at("x0")?, at("y0")?, 1.0, at("x1")?, at("y1")?, 1.0])
    };
    let (pen, usual_width, points) = match kind {
        "pen" => (Pen::Pen, 6.0, points(step)?),
        "brush" => {
            let (soft, flow) = dabs(0.5);
            (Pen::Brush { soft, flow }, 12.0, points(step)?)
        }
        "erase" => {
            let (soft, flow) = dabs(0.5);
            (Pen::Eraser { soft, flow }, 12.0, points(step)?)
        }
        "fill" => {
            let within = number(step, "tol").unwrap_or(24.0).round() as u8;
            let (across, down) = sheet;
            let pen = Pen::Fill {
                within,
                across,
                down,
            };
            (pen, 0.0, vec![need(step, "x")?, need(step, "y")?, 1.0])
        }
        "shape" => {
            let is_filled = is("fill");
            let pen = match step.get("shape").and_then(Value::as_str) {
                Some("line") => Pen::Line,
                Some("rect") => Pen::Box { is_filled },
                Some("ellipse") => Pen::Oval { is_filled },
                _ => return Err(UNKNOWN),
            };
            (pen, 4.0, corners()?)
        }
        _ => return Err(UNKNOWN),
    };
    let colour = match step.get("color").and_then(Value::as_str) {
        None | Some("" | "auto") => None,
        Some(colour) => Some(colour.parse::<Colour>().map_err(|_| UNKNOWN)?),
    };
    Ok(Stroke {
        pen,
        colour: colour.filter(|_| kind != "erase"),
        cover: number(step, "a").unwrap_or(1.0),
        width: number(step, "width").unwrap_or(usual_width),
        on: None,
        points,
    })
}

/// In threes. The first pad had no word of how hard the pen was pressed.
fn points(step: &Names) -> Result<Vec<f32>, &'static str> {
    let points = step.get("pts").and_then(Value::as_array).ok_or(UNKNOWN)?;
    let points: Option<Vec<f32>> = points
        .iter()
        .map(|one| one.as_f64().map(|one| one as f32))
        .collect();
    let points = points.ok_or(UNKNOWN)?;
    let each = if number(step, "s") == Some(3.0) { 3 } else { 2 };
    if points.is_empty() || points.len() % each != 0 {
        return Err(UNKNOWN);
    }
    if each == 3 {
        return Ok(points);
    }
    let pairs = points.chunks(2);
    Ok(pairs.flat_map(|at| [at[0], at[1], PRESSED]).collect())
}

fn number(of: &Names, name: &str) -> Option<f32> {
    of.get(name)?.as_f64().map(|number| number as f32)
}

fn need(of: &Names, name: &str) -> Result<f32, &'static str> {
    number(of, name).ok_or(UNKNOWN)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn page(layers: &Value) -> Row {
        let page = json!({ "id": "p", "w": 640, "h": 480, "layers": layers });
        row("p".into(), page.as_object().unwrap().clone())
    }

    fn pen(at: u32) -> Value {
        json!({ "k": "pen", "color": "auto", "width": 9, "s": 3, "pts": [at, 2, 0.5, 4, 5, 0.7] })
    }

    #[test]
    fn every_step_comes_as_it_was() {
        let page = page(
            &json!([{ "visible": true, "opacity": 1, "blend": "normal", "ops": [
                { "color": "auto", "width": 9, "pts": [1, 2, 3, 4] },
                { "k": "erase", "a": 0.5, "width": 36, "hardness": 0.75, "flow": 1, "s": 3, "pts": [1, 2, 1] },
                { "k": "brush", "color": "#7990DE", "width": 59, "hardness": 0.5, "flow": 0.7, "s": 3, "pts": [1, 2, 1] },
                { "k": "fill", "color": "#7990DE", "x": 10, "y": 20, "tol": 24 },
                { "k": "shape", "shape": "rect", "fill": true, "color": "#112233", "width": 4,
                  "x0": 1, "y0": 2, "x1": 3, "y1": 4 },
            ]}]),
        );
        let all = strokes(&page).unwrap();
        assert_eq!((all[0].pen, all[0].colour), (Pen::Pen, None));
        assert_eq!(all[0].points, [1.0, 2.0, PRESSED, 3.0, 4.0, PRESSED]);
        let (soft, flow) = (0.25, 1.0);
        assert_eq!(
            (all[1].pen, all[1].cover),
            (Pen::Eraser { soft, flow }, 0.5)
        );
        let (soft, flow) = (0.5, 0.7);
        assert_eq!(all[2].pen, Pen::Brush { soft, flow });
        assert_eq!(all[2].colour, Some(Colour(0x79_90de)));
        let (within, across, down) = (24, 640.0, 480.0);
        assert_eq!(
            all[3].pen,
            Pen::Fill {
                within,
                across,
                down
            }
        );
        assert_eq!(all[4].pen, Pen::Box { is_filled: true });
        assert_eq!(all[4].points, [1.0, 2.0, 1.0, 3.0, 4.0, 1.0]);
    }

    #[test]
    fn what_was_cleared_or_moved_is_where_it_ended() {
        let moved = json!({ "k": "move", "dx": 10, "dy": -1 });
        let page = page(&json!([{ "ops": [pen(1), { "k": "clear" }, pen(7), moved] }]));
        let all = strokes(&page).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].points, [17.0, 1.0, 0.5, 14.0, 4.0, 0.7]);
    }

    #[test]
    fn layers_come_only_when_they_look_the_same_on_one_sheet() {
        let erase = json!({ "k": "erase", "width": 3, "s": 3, "pts": [1, 2, 1] });
        let two = |above: Value| {
            strokes(&page(&json!([{ "ops": [pen(1)] }, above]))).map(|all| all.len())
        };
        assert_eq!(two(json!({ "ops": [pen(2)] })), Ok(2));
        assert_eq!(two(json!({ "ops": [], "visible": false })), Ok(1));
        assert_eq!(two(json!({ "ops": [pen(2), erase] })), Err(LAYERS));
        assert_eq!(two(json!({ "ops": [pen(2)], "opacity": 0.5 })), Err(LAYERS));
        assert_eq!(
            two(json!({ "ops": [pen(2)], "blend": "multiply" })),
            Err(LAYERS)
        );
        assert!(two(json!({ "ops": [pen(2)], "visible": false })).is_err());
        let merged = json!({ "k": "merge", "opacity": 1, "blend": "normal", "ops": [pen(3)] });
        assert_eq!(two(json!({ "ops": [pen(2), merged] })), Ok(3));
        assert!(strokes(&page(&json!([{ "ops": [] }]))).is_err());
    }
}
