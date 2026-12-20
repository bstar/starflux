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
            [0, 1]
                .iter()
                .all(|&i| a.panes[&(0, i)].watch.as_ref().unwrap().rows[0].is_some())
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
            for action in ["close", "split", "inbox", "projects", "help"] {
                a.action(action)?;
                let mut out = vec![0; w * h];
                a.draw(w as u16, h as u16, &mut out)?;
                let chrome = a.chrome.as_ref().unwrap();
                chrome.hits.validate()?;
                assert!(chrome.hits.hits.iter().any(|h| h.action == "layout"));
                assert_eq!(out[(h - 40) * w], 0x3a4046);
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
