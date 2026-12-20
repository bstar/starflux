use super::*;
#[test]
fn broker_fixture() -> anyhow::Result<()> {
    let mut b = broker::Broker::new()?;
    let s = b.open("Test", "Fake", (80, 24))?;
    let mut w = b.watch(&s, (80, 24))?;
    b.input(&s, "hello\r", false)?;
    for _ in 0..150 {
        w.poll()?;
        if w.rows
            .iter()
            .flatten()
            .flat_map(|r| &r.runs)
            .any(|r| r.text.contains("Received"))
        {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    anyhow::bail!("fixture did not respond")
}
fn wait(a: &mut App, check: impl Fn(&App) -> bool) -> Result<()> {
    for _ in 0..400 {
        a.poll()?;
        if check(a) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(5))
    }
    anyhow::bail!("fixture timeout")
}
fn text(a: &App, i: usize) -> String {
    a.panes[&(0, i)]
        .watch
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .flatten()
        .map(|r| {
            r.runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn switch_preserves_pty_draft_split_scroll_selection_and_routing() -> Result<()> {
    let mut a = App::new()?;
    a.reduced = true;
    assert!(!a.compact);
    a.action("split")?;
    a.sync(&Layout::new(&a, 1500, 880))?;
    wait(&mut a, |a| {
        text(a, 0).contains("Fixture commands") && text(a, 1).contains("Fixture commands")
    })?;
    let first = a.panes[&(0, 0)].source.clone();
    let second = a.panes[&(0, 1)].source.clone();
    a.input("draft-marker", true)?;
    wait(&mut a, |a| text(a, 0).contains("draft-marker"))?;
    a.scroll(5)?;
    let p = a.panes.get_mut(&(0, 0)).unwrap();
    p.select((0, 0), true);
    p.select((3, 30), false);
    let selection = p.selected_text();
    assert!(!selection.trim().is_empty());
    let offset = p.offset;
    assert!(offset > 0);
    let state = a.current();
    for width in [1500, 440, 440, 1500] {
        a.action("layout")?;
        a.sync(&Layout::new(&a, width, 880))?;
        wait(&mut a, |a| {
            [0, 1].iter().all(|&i| {
                a.panes[&(0, i)]
                    .watch
                    .as_ref()
                    .unwrap()
                    .rows
                    .first()
                    .is_some_and(Option::is_some)
            })
        })?;
        assert_eq!(a.current(), state);
        assert_eq!(a.panes[&(0, 0)].source, first);
        assert_eq!(a.panes[&(0, 1)].source, second);
        assert_eq!(a.panes[&(0, 0)].offset, offset);
        assert_eq!(a.panes[&(0, 0)].selected_text(), selection);
    }
    a.input("\r", false)?;
    wait(&mut a, |a| text(a, 0).contains("Received 'draft-marker'"))?;
    assert!(!text(&a, 1).contains("draft-marker"));
    a.action("cycle")?;
    a.action("release")?;
    a.action("layout")?;
    assert!(!a.capture);
    a.input("discarded\r", false)?;
    a.action("capture")?;
    a.input("second-only\r", false)?;
    wait(&mut a, |a| text(a, 1).contains("Received 'second-only'"))?;
    assert!(!text(&a, 1).contains("discarded"));
    assert!(!text(&a, 0).contains("second-only"));
    a.action("project2")?;
    a.sync(&Layout::new(&a, 1500, 880))?;
    assert!(!a.capture && a.panes.values().all(|p| p.watch.is_none()));
    a.action("project0")?;
    a.sync(&Layout::new(&a, 1500, 880))?;
    wait(&mut a, |a| text(a, 1).contains("second-only"))?;
    assert_eq!(a.panes[&(0, 1)].source, second);
    Ok(())
}
#[test]
fn render_both_widths_and_overlays() -> Result<()> {
    let mut a = App::new()?;
    for (w, h) in [(440, 440), (440, 840), (1500, 880)] {
        for compact in [false, true] {
            a.compact = compact;
            for action in ["close", "split", "sessions", "tabs", "projects", "help"] {
                a.action(action)?;
                let mut out = vec![0; w * h];
                a.draw(w as u16, h as u16, &mut out)?;
                let chrome = a.chrome.as_ref().unwrap();
                chrome.hits.validate()?;
                assert!(chrome.hits.hits.iter().any(|h| h.action == "layout"));
                assert_eq!(
                    out[(h - 40) * w],
                    if a.menu.is_some() { 0x16191d } else { 0x353b40 }
                );
            }
        }
    }
    Ok(())
}

#[test]
fn quiet_input_under_stream_and_history_search() -> Result<()> {
    let mut a = App::new()?;
    a.action("split")?;
    a.sync(&Layout::new(&a, 1500, 860))?;
    wait(&mut a, |a| {
        text(a, 0).contains("Fixture commands") && text(a, 1).contains("Fixture commands")
    })?;
    a.action("search")?;
    a.search = Some("north ridge".to_string());
    a.find();
    assert_eq!(a.panes[&(0, 0)].selected_text(), "north ridge");
    a.action("end")?;
    a.input("stream\r", false)?;
    wait(&mut a, |a| text(a, 0).contains("ridge scan"))?;
    a.action("cycle")?;
    let mut latencies = Vec::new();
    for i in 0..10 {
        let start = Instant::now();
        a.input(&format!("echo-{i}\r"), false)?;
        wait(&mut a, |a| {
            text(a, 1).contains(&format!("Received 'echo-{i}'"))
        })?;
        latencies.push(start.elapsed().as_millis());
    }
    assert!(!text(&a, 0).contains("echo-"));
    assert!(!text(&a, 0).contains("sample 099"));
    println!("Quiet PTY input to parsed response (ms, 5 ms polling): {latencies:?}");
    Ok(())
}

#[test]
fn menu_uses_complete_indices_and_current_portfolio_order() -> Result<()> {
    let mut c = Catalog::fixture();
    for i in 8..55 {
        let mut item = Catalog::fixture().projects.remove(0);
        item.id = format!("project-{i}");
        item.name = format!("Project {i}");
        c.projects.push(item);
        c.groups[2].items.push(i);
    }
    let mut a = App::start(c, false)?;
    a.action("project42")?;
    assert_eq!(a.project, 42);
    a.action("projects")?;
    let menu = a.menu.unwrap();
    assert_eq!(menu.entries(&a)[a.choice].1, "project42");
    a.action("project999")?;
    assert_eq!(a.project, 42);
    a.action("sessions")?;
    assert_eq!(a.menu.unwrap().entries(&a)[a.choice].1, "session0");
    a.action("close")?;
    a.action("split")?;
    a.action("zoom1")?;
    assert!(!a.current().split);
    assert_eq!(a.current().tab, 1);
    Ok(())
}

/// Explicit local check. No PTY input, resize, launch or workspace writes.
#[test]
#[ignore = "requires an existing local FLUX workspace and broker"]
fn observe_existing_workspace() -> Result<()> {
    let mut a = App::start(Catalog::load(None)?, true)?;
    let sid = a.catalog.selected;
    let project = a.item().id.clone();
    let name = a.item().name.clone();
    let source = a.item().tabs[a.current().tab].source.clone();
    let observe = |a: &mut App| -> Result<()> {
        for compact in [false, true] {
            a.compact = compact;
            a.chrome = None;
            let mut pixels = vec![0; 1343 * 1020];
            a.draw(1343, 1020, &mut pixels)?;
            wait(a, |a| {
                a.panes
                    .get(&a.key())
                    .and_then(|p| p.watch.as_ref())
                    .is_some_and(|w| {
                        !w.rows.is_empty() && w.rows.iter().flatten().any(|r| !r.runs.is_empty())
                    })
            })?;
            a.draw(1343, 1020, &mut pixels)?;
            assert!(a.notice.is_none(), "{:?}", a.notice);
            assert_eq!(a.panes[&a.key()].source, *source.as_ref().unwrap());
            let hits = &a.chrome.as_ref().unwrap().hits;
            hits.validate()?;
            assert!(hits.hits.iter().any(|h| h.action == "sessions"));
            assert!(!hits.hits.iter().any(|h| h.action == "inbox"));
            a.action("sessions")?;
            a.draw(1343, 1020, &mut pixels)?;
            let hits = &a.chrome.as_ref().unwrap().hits;
            let row = hits
                .hits
                .iter()
                .find(|h| h.action == format!("session{sid}"))
                .unwrap();
            assert_eq!(
                hits.hit(row.rect.x + 2, row.rect.y + 2).unwrap().action,
                row.action
            );
            a.action("close")?;
        }
        Ok(())
    };
    observe(&mut a)?;
    let second = (sid + 1) % a.catalog.sessions.len();
    if second != sid {
        a.action(&format!("session{second}"))?;
        assert_eq!(a.catalog.selected, second);
        assert!(a.panes.is_empty());
        a.action(&format!("session{sid}"))?;
        assert_eq!(a.item().id, project);
        observe(&mut a)?;
    }
    println!("Restored project {name} and original PTY in both layouts");
    Ok(())
}
