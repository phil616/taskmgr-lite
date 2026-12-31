#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ui;

use std::{env, fs, path::PathBuf};

use anyhow::{Context as _, Result, bail};
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use taskmgr_lite::db::Store;

const USAGE: &str = "taskmgr-lite [--db <SQLite 文件路径>] | --help | --version | --license";

fn database_path() -> Result<Option<PathBuf>> {
    let mut args = env::args_os().skip(1);
    let path = match args.next() {
        Some(flag) if flag == "--help" || flag == "-h" => {
            println!("{USAGE}\n默认保存到系统的本地应用数据目录。");
            return Ok(None);
        }
        Some(flag) if flag == "--version" || flag == "-V" => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            return Ok(None);
        }
        Some(flag) if flag == "--license" => {
            println!("{}\n{}", include_str!("../LICENSE"), include_str!("../assets/LICENSE-LUCIDE"));
            return Ok(None);
        }
        Some(flag) if flag == "--db" => {
            let p = args.next().context("--db 需要一个 SQLite 文件路径")?;
            if p.is_empty() || p == ":memory:" || args.next().is_some() {
                bail!("用法为 {USAGE}");
            }
            env::current_dir()?.join(p)
        }
        None => dirs::data_local_dir()
            .context("未找到数据目录，请使用 --db 指定文件")?
            .join(env!("CARGO_PKG_NAME"))
            .join("taskmgr.sqlite3"),
        _ => bail!("用法为 {USAGE}"),
    };
    Ok(Some(path))
}

fn window_options(cx: &App, store: Option<&Store>) -> WindowOptions {
    let available = cx.primary_display().map(|d| d.bounds().size).unwrap_or(size(px(1440.), px(900.)));
    let saved = store
        .and_then(|db| db.preference("window").ok().flatten())
        .and_then(|s| serde_json::from_str::<[f32; 2]>(&s).ok());
    let [width, height] = saved.unwrap_or([1240., 810.]);
    let max_w = (f32::from(available.width) - 32.).max(350.);
    let max_h = (f32::from(available.height) - 70.).max(300.);
    let min = size(px(640f32.min(max_w)), px(480f32.min(max_h)));
    let initial = size(px(width.clamp(min.width.into(), max_w)), px(height.clamp(min.height.into(), max_h)));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, initial, cx))),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions { title: Some("Taskmgr Lite".into()), ..Default::default() }),
        app_id: Some("io.github.phil616.TaskmgrLite".into()),
        ..Default::default()
    }
}

fn main() -> Result<()> {
    let Some(path) = database_path()? else {
        return Ok(());
    };
    let store = (|| -> Result<Store> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).context("无法创建数据目录")?;
        }
        Store::open(&path)
    })();
    gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).run(move |cx| {
        ui::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = window_options(cx, store.as_ref().ok());
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| ui::Screen::new(store, path, window, cx))
        });
        cx.spawn(async move |cx| match opening.await {
            Ok(_) => cx.update(|cx| cx.activate(true)),
            Err(error) => {
                eprintln!("打开窗口失败：{error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    Ok(())
}
