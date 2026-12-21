mod common;

use common::*;
use zygo_plugins::{embedded, select::selection, snapshot::delivered_in, work_size};

#[test]
fn approved_definition_data() {
    let fx = Fx::new();
    let bytes = embedded::files().into_iter().find(|(p, _)| p == "work-sizes/dumpling.md").unwrap().1;
    let text = std::str::from_utf8(&bytes).unwrap();
    let demo = PluginSpec::new("demo").file("work-sizes/dumpling.md", text).file("output-styles/style.md", "Style.\n");
    let data = PluginSpec::new("data").file("work-sizes/dumpling.md", text);
    let (paths, cfg) = stored(&fx, &[demo, data], "");
    let sel = selection(&cfg, None);
    {
        let d = delivered_in(&paths, &sel, None, far()).unwrap();
        assert!(work_size::from_delivered(&paths, &d.plugins, "team:demo:dumpling").is_none());
        assert!(work_size::from_delivered(&paths, &d.plugins, "team:data:dumpling").is_some());
    }
    approve(&paths, "team", "demo");
    let d = delivered_in(&paths, &sel, None, far()).unwrap();
    let size = work_size::from_delivered(&paths, &d.plugins, "team:demo:dumpling").unwrap();
    assert_eq!(size.scale, [1, 2, 3, 5, 8, 13, 20]);
    assert_eq!(size.symbol, "🥟");
    assert_eq!(size.body, include_str!("../../../docs/sizing.md"));
    assert!(work_size::from_delivered(&paths, &d.plugins, "team:demo:missing").is_none());
    for metadata in [
        "name = 1\nsymbol = 'x'\nscale = [1]",
        "name = 'X'\nsymbol = true\nscale = [1]",
        "name = 'X'\nsymbol = 'x'\nscale = ['1']",
        "name = 'X'\nsymbol = 'x'\nscale = [-1]",
        "name = \"unterminated\nsymbol = 'x'\nscale = [1]",
        "name = 'X'\nsymbol = 'x'\nscale = [1",
        "name = 'X' trailing\nsymbol = 'x'\nscale = [1]",
        "name = 'X'\nname = 'Y'\nsymbol = 'x'\nscale = [1]",
        "name = 'X'\nscale = [1]",
        "name = ' '\nsymbol = 'x'\nscale = [1]",
        "name = 'X'\nsymbol = ''\nscale = [1]",
        "name = 'X'\nsymbol = 'x'\nscale = []",
        "name = 'X'\nsymbol = 'x'\nscale = [0]",
        "name = 'X'\nsymbol = 'x'\nscale = [0, 1]",
        "name = 'X'\nsymbol = 'x'\nscale = [1, 2, 2]",
        "name = 'X'\nsymbol = 'x'\nscale = [2, 1]",
        "name = 'X'\nsymbol = 'x'\nscale = [1, 3, 2]",
    ] {
        let invalid = format!("+++\n{metadata}\n+++\nBody");
        assert!(work_size::parse("team:demo:x", invalid.as_bytes()).is_none(), "{metadata}");
    }
    for invalid in ["", "+++\nname = 'X'\nsymbol = 'x'\nscale = [1]\n", "+++\nname = 'X'\nsymbol = 'x'\nscale = [1]\n+++\n "] {
        assert!(work_size::parse("team:demo:x", invalid.as_bytes()).is_none());
    }
    let alternative = "+++\nname = 'Alternative'\nsymbol = \"x\"\nscale = [\n  0x1, # one\n  2,\n]\n+++\nBody\n";
    let parsed = work_size::parse("team:demo:x", alternative.as_bytes()).unwrap();
    assert_eq!(parsed.name, "Alternative");
    assert_eq!(parsed.scale, [1, 2]);
    assert_eq!(parsed.body, "Body\n");
    let p = d.plugins.iter().find(|p| p.id.to_string() == "team:demo").unwrap();
    std::fs::write(p.dir.join("work-sizes/dumpling.md"), "changed").unwrap();
    assert!(work_size::from_delivered(&paths, &d.plugins, "team:demo:dumpling").is_none());
}
