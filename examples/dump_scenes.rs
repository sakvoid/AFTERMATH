use aftermath::config::{AppDirs, AppearanceConfig};
use aftermath::scenes::{render_scene, SceneSignals, ThemeId};
use aftermath::ui::render::draw_frame;
use aftermath::ui::state::{AppState, AppView, LoadedWorkspaceData};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::time::Instant;

fn main() {
    let target = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    if target == "frame" || target == "splash" {
        let tmp = std::env::temp_dir().join("aftermath-ui-inspect");
        let mut state = AppState::new(
            AppDirs::from_root(&tmp),
            AppearanceConfig::default(),
            None,
            None,
            false,
            AppView::Overview,
            target == "splash",
            LoadedWorkspaceData::default(),
        );
        let now = if target == "splash" {
            let start = Instant::now();
            state.splash_started_at = Some(start);
            start + std::time::Duration::from_millis(1900)
        } else {
            Instant::now()
        };
        let mut term = Terminal::new(TestBackend::new(136, 42)).unwrap();
        term.draw(|f| draw_frame(f, &state, now)).unwrap();
        let buf = term.backend().buffer();
        for y in 0..buf.area.height {
            let mut row = String::new();
            for x in 0..buf.area.width {
                row.push_str(buf.cell((x, y)).unwrap().symbol());
            }
            println!("{row}");
        }
        return;
    }

    let sig = SceneSignals::default();
    for id in ThemeId::ALL {
        if target != "all" && target != id.as_str() {
            continue;
        }
        println!("================ {} ================", id.as_str());
        let g = render_scene(id, 60, 26, 1.2, 331, &sig);
        for row in g.to_plain_rows() {
            println!("{row}");
        }
    }
}
