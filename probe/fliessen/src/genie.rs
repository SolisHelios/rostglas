// Übernommen aus GroveShell, apps/ui/src/imp/genie.rs, und geändert.
// Quelle: https://github.com/arjolpanci/GroveShell
// Lizenz: Apache-2.0 (Text: LICENSE-APACHE im Hauptordner dieses Repos).
// Geändert: nur der Effekt selbst, deutsche Kommentare, Koordinaten ohne Monitor-Versatz.

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DeviceContext, D2D1_BITMAP_BRUSH_PROPERTIES1, D2D1_EXTEND_MODE_CLAMP,
    D2D1_INTERPOLATION_MODE_LINEAR,
};

/// So lange bleibt das letzte Bild über dem wiederhergestellten Fenster, damit es sich
/// darunter neu zeichnen kann und nichts aufblitzt.
pub const RESTORE_LINGER_MS: f32 = 160.0;

// Breite, hohe Streifen wären an den gebogenen Seiten als Stufen zu sehen.
const STRIP_PX: i32 = 6;
const MIN_STRIPS: usize = 48;
const MAX_STRIPS: usize = 200;

pub fn strips_for(height: i32) -> usize {
    ((height.max(0) / STRIP_PX) as usize).clamp(MIN_STRIPS, MAX_STRIPS)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Die Verformung bei `t` (0 = das Fenster, 1 = im Symbol) als `strips + 1` Zeilenkanten
/// von oben nach unten: je Zeile y, linkes und rechtes Ende. Nur für ein Ziel unterhalb.
pub fn genie_strips(from: RECT, to: RECT, t: f32, strips: usize) -> Vec<(f32, f32, f32)> {
    let (fl, ft, fr, fb) = (from.left as f32, from.top as f32, from.right as f32, from.bottom as f32);
    let (tl, tt, tr, tb) = (to.left as f32, to.top as f32, to.right as f32, to.bottom as f32);
    // Erst biegen sich die Seiten zum Symbol, dann rutscht das Bild hinein.
    let bend = smoothstep(0.0, 0.48, t);
    let slide = smoothstep(0.18, 1.0, t);
    let reach = (tb - ft).max(1.0);
    (0..=strips)
        .map(|i| {
            let v = i as f32 / strips.max(1) as f32;
            // Die unteren Zeilen wandern zuerst, so fließt es statt zu schrumpfen.
            let s = slide.powf(2.0 - v);
            let y = lerp(ft + v * (fb - ft), tt + v * (tb - tt), s);
            let curve = ((y - ft) / reach).clamp(0.0, 1.0);
            let k = (bend * (curve * curve * (3.0 - 2.0 * curve))).max(s);
            (y, lerp(fl, tl, k), lerp(fr, tr, k))
        })
        .collect()
}

/// Deckkraft: kurz vor dem Symbol ausblenden; beim Herausfließen erst deckend bleiben,
/// während das Fenster neu zeichnet, dann darüber auflösen.
pub fn picture_opacity(t: f32, since_restore_ms: f32) -> f32 {
    (1.0 - smoothstep(0.80, 1.0, t)) * (1.0 - smoothstep(90.0, RESTORE_LINGER_MS, since_restore_ms))
}

/// Zeichnet `picture` (`pw` x `ph`) entlang der Zeilen aus [`genie_strips`]: je Streifen
/// ein Trapez mit dem passenden Ausschnitt. Nur zwischen BeginDraw und EndDraw aufrufen.
pub unsafe fn draw_genie(
    ctx: &ID2D1DeviceContext,
    picture: &ID2D1Bitmap,
    pw: f32,
    ph: f32,
    opacity: f32,
    rows: &[(f32, f32, f32)],
) -> windows::core::Result<()> {
    let band = ph / rows.len().saturating_sub(1).max(1) as f32;
    let factory = ctx.GetFactory()?;
    let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
    };
    let brush = ctx.CreateBitmapBrush(picture, Some(&props), None)?;
    brush.SetOpacity(opacity);
    for (i, pair) in rows.windows(2).enumerate() {
        let (top, bottom) = (pair[0], pair[1]);
        // Gemeinsame Pixelkanten: sonst würden sich durchsichtige Nachbarstreifen doppelt mischen.
        let (y0, y1) = (top.0.round(), bottom.0.round());
        if y1 <= y0 {
            continue;
        }
        let geometry = factory.CreatePathGeometry()?;
        let sink = geometry.Open()?;
        sink.BeginFigure(D2D_POINT_2F { x: top.1, y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLines(&[
            D2D_POINT_2F { x: top.2, y: y0 },
            D2D_POINT_2F { x: bottom.2, y: y1 },
            D2D_POINT_2F { x: bottom.1, y: y1 },
        ]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        // Der Bildausschnitt wird auf die mittlere Breite gestreckt und entlang der Mitte geschert.
        let left = (top.1 + bottom.1) / 2.0;
        let width = ((top.2 + bottom.2) / 2.0 - left).max(0.01);
        let sy = (bottom.0 - top.0) / band;
        let shift = ((bottom.1 - top.1) + (bottom.2 - top.2)) * 0.5;
        brush.SetTransform(&Matrix3x2 {
            M11: width / pw.max(1.0),
            M12: 0.0,
            M21: shift / band,
            M22: sy,
            M31: left - (i as f32 + 0.5) * shift,
            M32: top.0 - i as f32 * band * sy,
        });
        ctx.FillGeometry(&geometry, &brush, None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: RECT = RECT { left: 200, top: 100, right: 1000, bottom: 700 };
    const TO: RECT = RECT { left: 900, top: 1000, right: 948, bottom: 1048 };

    #[test]
    fn genie_starts_as_the_window() {
        let rows = genie_strips(FROM, TO, 0.0, 48);
        assert_eq!(rows.len(), 49);
        assert!((rows[0].0 - FROM.top as f32).abs() < 0.01);
        assert!((rows[48].0 - FROM.bottom as f32).abs() < 0.01);
        for (_, l, r) in &rows {
            assert!((l - FROM.left as f32).abs() < 0.01 && (r - FROM.right as f32).abs() < 0.01);
        }
    }

    #[test]
    fn genie_ends_in_the_icon() {
        for (y, l, r) in genie_strips(FROM, TO, 1.0, 48) {
            assert!(y >= TO.top as f32 - 0.01 && y <= TO.bottom as f32 + 0.01, "y {y}");
            assert!(l >= TO.left as f32 - 0.01 && r <= TO.right as f32 + 0.01, "{l}..{r}");
        }
    }

    #[test]
    fn rows_stay_ordered_throughout_the_slide() {
        // Der zweite Fall ist ein Fenster über den ganzen Arbeitsbereich, das Ziel liegt darin.
        let full = (RECT { left: -7, top: 0, right: 1927, bottom: 1147 }, RECT { left: 936, top: 1084, right: 984, bottom: 1132 });
        for (from, to) in [(FROM, TO), full] {
            for tick in 0..=100 {
                let rows = genie_strips(from, to, tick as f32 / 100.0, MAX_STRIPS);
                assert!(rows.windows(2).all(|pair| pair[0].0 < pair[1].0));
                assert!(rows.iter().all(|&(_, left, right)| left < right));
            }
        }
    }
}
