//! Scripts on a world ([`cubit_world::script`]): what they see, what is
//! made of what they set, and that nothing is when they fail.

mod common;

use common::{TempDir, world};
use cubit_world::mask::Mask;
use cubit_world::objects::ObjectKey;
use cubit_world::region::Region;
use cubit_world::script::{FUNCTIONS, ScriptFailure, ScriptInput, ScriptRun, problem};
use cubit_world::stage::{Progress, Selection, Stage, Summary};
use cubit_world::{Dimension, Error};

const OVERWORLD: Dimension = Dimension::Overworld;

struct Scene {
    _dir: TempDir,
    stage: Stage,
}

impl Scene {
    fn new(name: &str) -> Self {
        let dir = TempDir::new(name);
        let world = world(&dir.0);
        let stage = Stage::open(&dir.0.join("stage"), &world).unwrap();
        Self { _dir: dir, stage }
    }

    fn run_with(&self, source: &str, settings: &[(&str, &str)]) -> Result<ScriptRun, ScriptFailure> {
        let settings: Vec<(String, String)> =
            settings.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        let input = ScriptInput { source, settings: &settings, seed: 3, name: "Test" };
        let region = Region::Box(Selection::between([2, 70, 2], [9, 73, 9]));
        self.stage.run_script(&input, OVERWORLD, &region, &Progress::new())
    }

    fn run(&self, source: &str) -> ScriptRun {
        self.run_with(source, &[]).unwrap_or_else(|e| panic!("{e}"))
    }

    fn apply(&mut self, source: &str) -> Summary {
        let op = self.run(source).operation.expect("something changed");
        let counted = self.stage.preview(&op).unwrap();
        let summary = self.stage.apply(&op).unwrap();
        assert_eq!((counted.blocks, counted.chunks), (summary.blocks, summary.chunks));
        summary
    }

    fn block(&self, p: [i32; 3]) -> String {
        self.stage.block_state(OVERWORLD, p).unwrap().unwrap().0.to_string()
    }
}

fn message(e: ScriptFailure) -> (String, u32) {
    match e {
        ScriptFailure::Script { error, .. } => (error.message, error.line),
        ScriptFailure::World(e) => panic!("{e}"),
    }
}

#[test]
fn a_script_sees_what_it_set_and_the_rest_as_staged() {
    let mut scene = Scene::new("script-sees");
    scene.apply(
        "for (const { x, y, z } of selection) world.set(x, y, z, 'air'); world.set(2, 70, 2, 'stone');",
    );
    let run = scene.run(
        "print(world.get(2, 70, 2), world.name(3, 70, 2), world.edition, world.dimension);
         world.set(3, 70, 2, 'oak_log[axis=x]');
         print(world.get(3, 70, 2), world.property(3, 70, 2, 'axis'), world.is(3, 70, 2, '##logs'));
         print(world.highest(3, 2), world.get(3, 4000, 2), world.set(3, 4000, 2, 'stone'));
         print([...selection].length, selection.blocks, [...selection.columns].length, selection.contains(1, 70, 2));",
    );
    assert_eq!(
        run.lines,
        ["stone air java overworld", "oak_log[axis=x] x true", "70 null false", "256 256 64 false"]
    );
    assert_eq!(scene.block([3, 70, 2]), "minecraft:air", "running stages nothing");
}

#[test]
fn it_is_one_step_that_undo_takes_back() {
    let mut scene = Scene::new("script-step");
    let summary = scene.apply("// @name Pillars\nfor (const { x, z } of selection.columns) if (x % 2 && z % 2) for (let y = 70; y < 74; y++) world.set(x, y, z, '2 stone, dirt');");
    assert_eq!((summary.name.as_str(), summary.blocks), ("Pillars", 64));
    let region = Region::Box(Selection::between([2, 70, 2], [9, 73, 9]));
    let count = |stage: &Stage, what: &str| {
        let mask = Mask::parse(what, stage.world_version()).unwrap();
        stage.find(OVERWORLD, &mask, Some(&region), [0, 0, 0], &Progress::new()).unwrap().total
    };
    let (stone, dirt) = (count(&scene.stage, "stone"), count(&scene.stage, "dirt"));
    assert!(stone + dirt == 64 && stone > dirt && dirt > 5, "{stone} {dirt}");
    scene.stage.undo().unwrap();
    assert_eq!(count(&scene.stage, "stone,dirt"), 0);
    scene.stage.redo().unwrap();
    assert_eq!(count(&scene.stage, "stone"), stone);
}

#[test]
fn nothing_set_anew_is_no_change() {
    let scene = Scene::new("script-same");
    let run = scene.run("for (const { x, y, z } of selection) { const was = world.get(x, y, z); world.set(x, y, z, 'stone'); world.set(x, y, z, was); }");
    assert!(run.operation.is_none());
    assert_eq!(scene.run("print(1);").lines, ["1"]);
}

#[test]
fn chests_signs_and_mobs() {
    let mut scene = Scene::new("script-data");
    scene.apply(
        "world.set(4, 70, 4, 'chest'); world.setItem(4, 70, 4, 3, 'diamond', 5); world.setName(4, 70, 4, 'Loot');
         world.copy(4, 70, 4, 6, 70, 4);
         world.set(5, 70, 5, 'oak_sign'); world.setSign(5, 70, 5, ['a', 2]);
         world.summon(7.5, 70, 7.5, 'armor_stand', '{NoGravity:1b}');",
    );
    let run = scene.run(
        "for (const x of [4, 6]) { const [stack] = world.data(x, 70, 4).Items; print(stack.id, stack.count, stack.Slot); }
         print(world.data(5, 70, 5).front_text.messages.join('|'), world.data(2, 70, 2));
         for (const e of world.entities()) { print(e.type, e.x, world.entityData(e).NoGravity); world.removeEntity(e); }
         print(world.entities().length);
         world.set(4, 70, 4, 'stone'); print(world.data(4, 70, 4));",
    );
    assert_eq!(
        run.lines,
        ["minecraft:diamond 5 3", "minecraft:diamond 5 3", "a|2||", "armor_stand 7.5 1", "0", "null"]
            .map(|l| if l == "a|2||" { "a|2|| null" } else { l })
    );
    let summary = scene.stage.apply(&run.operation.unwrap()).unwrap();
    assert_eq!(summary.entities, 1);
    assert_eq!(summary.removed.get("minecraft:chest"), Some(&1), "the chest lost is told");
    let region = Region::Box(Selection::between([0, 64, 0], [15, 79, 15]));
    let left = scene.stage.objects(OVERWORLD, &region, &Progress::new()).unwrap();
    assert!(!left.iter().any(|o| matches!(o.key, ObjectKey::Entity(_)) && o.id.contains("armor_stand")));
}

#[test]
fn a_script_that_fails_says_where_and_changes_nothing() {
    let scene = Scene::new("script-fails");
    for (source, line, words) in [
        ("world.set(2, 70, 2, 'stone');\nworld.set(3, 70, 2, 'no_such');", 2, "no_such is not a block"),
        ("\n\nworld.set(2, 70);", 3, "z is a number"),
        ("world.get('a', 1, 2);", 1, "x is a number within the world, not a text"),
        ("world.is(2, 70, 2, '##none');", 1, "##logs"),
        ("world.setItem(2, 70, 2, 0, 'stick');", 1, "holds nothing"),
        ("world.setBiome(2, 70, 2, 'nowhere');", 1, "not a biome"),
        ("world.removeEntity({});", 1, "world.entities()"),
        ("world.set = 5;", 1, "cannot be changed"),
        ("settings.x = 5;", 1, "cannot be changed"),
        ("world.setData(2, 70, 2, '{');", 1, ""),
    ] {
        let (said, at) = message(scene.run_with(source, &[]).expect_err(source));
        assert_eq!(at, line, "{source}: {said}");
        assert!(said.contains(words), "{source}: {said}");
    }
    assert_eq!(scene.stage.history().len(), 0);
}

#[test]
fn settings_are_what_was_given_or_what_the_script_has() {
    let scene = Scene::new("script-settings");
    let source = "// @setting n integer 4 1..9 How many\n// @setting b yesno yes Really\n// @setting how choice rows|random\nprint(settings.n + 1, settings.b, settings.how);";
    assert_eq!(scene.run(source).lines, ["5 true rows"]);
    let run = scene.run_with(source, &[("n", "7"), ("b", "no"), ("how", "random")]).unwrap();
    assert_eq!(run.lines, ["8 false random"]);
    for (key, value, words) in
        [("n", "12", "at most 9"), ("how", "x", "one of rows, random"), ("z", "1", "no setting z")]
    {
        let (said, _) = message(scene.run_with(source, &[(key, value)]).unwrap_err());
        assert!(said.contains(words), "{said}");
    }
}

#[test]
fn it_stops_when_it_is_told_to() {
    let scene = Scene::new("script-stops");
    let progress = Progress::new();
    let region = Region::Box(Selection::between([2, 70, 2], [9, 73, 9]));
    let input = ScriptInput { source: "while (true) {}", settings: &[], seed: 1, name: "Test" };
    let out = std::thread::scope(|s| {
        let run = s.spawn(|| scene.stage.run_script(&input, OVERWORLD, &region, &progress));
        std::thread::sleep(std::time::Duration::from_millis(50));
        progress.cancel();
        run.join().unwrap()
    });
    assert!(matches!(out, Err(ScriptFailure::World(Error::Cancelled))));
}

#[test]
fn land_the_game_has_not_made_is_told() {
    let scene = Scene::new("script-ungenerated");
    let run = scene.run("print(world.set(90000, 70, 0, 'stone'), world.get(90000, 70, 0));");
    assert_eq!((run.lines[0].as_str(), run.ungenerated, run.operation.is_none()), ("false null", 1, true));
}

/// Whatever a script hands a function of the world, it is answered or refused.
#[test]
fn no_argument_breaks_it() {
    let scene = Scene::new("script-arguments");
    let odd = "const odd = [undefined, null, NaN, Infinity, -1e300, 2 ** 31, -0.5, 4, 70, true, '', 'stone', 'chest', '{', '##', '\\u{1F600}', [], [[]], {}, { id: 'zz' }, () => 1, new Map(), world, selection];
        let n = 0; const any = () => odd[(n = (n * 31 + 7) % 10007) % odd.length];";
    let mut source = odd.to_owned();
    for (name, _) in FUNCTIONS {
        source.push_str(&format!("for (let i = 0; i < 400; i++) {{ n += i; try {{ world.{name}(any(), any(), any(), any(), any(), any()); }} catch (e) {{}} try {{ world.{name}(4, 71, 4, any(), any(), any()); }} catch (e) {{}} }}\n"));
    }
    source.push_str("for (let i = 0; i < 400; i++) { n += i; try { noise(any(), any(), any(), any()); selection.contains(any(), any(), any()); } catch (e) {} } print('through');");
    let run = scene.run(&source);
    assert_eq!(run.lines.last().map(String::as_str), Some("through"));
    if let Some(op) = run.operation {
        scene.stage.preview(&op).unwrap();
    }
}

#[test]
fn the_scripts_that_come_with_cubit_read_and_run() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/scripts");
    let scene = Scene::new("script-samples");
    let mut seen = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let source = std::fs::read_to_string(&path).unwrap();
        assert_eq!(problem(&source), None, "{}", path.display());
        scene.run(&source);
        seen += 1;
    }
    assert!(seen >= 6);
}

#[test]
fn the_guide_tells_every_function_and_its_script_runs() {
    let guide = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/scripts.md");
    let guide = std::fs::read_to_string(guide).unwrap().replace("\r\n", "\n");
    for (name, _) in FUNCTIONS {
        assert!(guide.contains(&format!("`world.{name}(")), "{name} is not in docs/scripts.md");
    }
    let example = guide.split("```js\n").nth(1).and_then(|s| s.split("```").next()).unwrap();
    assert!(Scene::new("script-guide").run(example).lines.is_empty());
}
