//! Import validation fixtures (one failing fixture per rule), the export to import round
//! trip through the page library, and a deterministic fuzz pass (fixed seed, fixed count).

use super::*;
use crate::pages::legacy::LegacyPage;
use crate::pages::library::PageLibrary;
use crate::pages::model::{
    FaceId, NodeId, PageId, RangeConfig, Row, RowKind, SensorBinding, SensorSelector, TemplateId,
    Tile,
};
use crate::pages::store::{INDEX_FILE, startup};
use crate::pages::templates::{PERFORMANCE_TEMPLATE_ID, template_page};
use serde_json::{Value, json};
use std::fs;

fn reg() -> FaceRegistry {
    FaceRegistry::builtin()
}

fn tmp_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("nexus_xfer_{name}_{}_{nanos}", std::process::id()))
}

fn boot(dir: &Path, write: bool) -> PageLibrary {
    let s = startup(dir, &LegacyPage::default_summary(), &reg(), write);
    let (lib, _) = PageLibrary::open(dir, write, &s, &reg());
    lib.check_invariants().expect("invariants after start");
    lib
}

fn perf_page() -> Page {
    template_page(&TemplateId(PERFORMANCE_TEMPLATE_ID.to_string())).expect("performance template")
}

/// The exported JSON of the Performance template as a `Value`, the base of most fixtures.
fn base_value() -> Value {
    let bytes = export_page_bytes(&perf_page()).expect("export");
    serde_json::from_slice(&bytes).expect("export is JSON")
}

fn bytes_of(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).expect("serialize")
}

fn import_value(v: &Value) -> Result<Page, ImportError> {
    import_page_bytes(&bytes_of(v), &reg())
}

/// A page serialized as an export file, with no checks, so a fixture can break a limit.
fn import_raw_page(page: &Page) -> Result<Page, ImportError> {
    import_page_bytes(&export_page_bytes(page).expect("export"), &reg())
}

fn assert_invalid(r: Result<Page, ImportError>, needle: &str) {
    match r {
        Err(ImportError::Invalid(msg)) => {
            assert!(msg.contains(needle), "message `{msg}` lacks `{needle}`");
        }
        other => panic!("expected Invalid({needle}), got {other:?}"),
    }
}

/// Every id blanked and the title cleared: two pages that differ only by ids and title
/// compare equal.
fn normalized(page: &Page) -> Page {
    let mut p = page.clone();
    p.id = PageId(String::new());
    p.title = String::new();
    let blank = || NodeId(String::new());
    for row in &mut p.rows {
        row.id = blank();
        for col in &mut row.columns {
            col.id = blank();
            for sec in &mut col.sections {
                sec.id = blank();
                for tile in &mut sec.tiles {
                    tile.id = blank();
                    for b in &mut tile.bindings {
                        b.id = blank();
                    }
                }
            }
        }
    }
    p
}

fn all_node_ids(page: &Page) -> Vec<String> {
    let mut out = Vec::new();
    for row in &page.rows {
        out.push(row.id.0.clone());
        for col in &row.columns {
            out.push(col.id.0.clone());
            for sec in &col.sections {
                out.push(sec.id.0.clone());
                for tile in &sec.tiles {
                    out.push(tile.id.0.clone());
                    out.extend(tile.bindings.iter().map(|b| b.id.0.clone()));
                }
            }
        }
    }
    out
}

fn first_tile_mut(page: &mut Page) -> &mut Tile {
    page.rows
        .iter_mut()
        .flat_map(|r| &mut r.columns)
        .flat_map(|c| &mut c.sections)
        .flat_map(|s| &mut s.tiles)
        .next()
        .expect("a tile")
}

// ----- Export ---------------------------------------------------------------------------

#[test]
fn export_writes_the_envelope_and_exported_by() {
    let page = perf_page();
    let v: Value = serde_json::from_slice(&export_page_bytes(&page).unwrap()).unwrap();
    assert_eq!(v["format"], "nexus.page");
    assert_eq!(v["version"], 1);
    assert_eq!(v["exportedBy"], Value::String(exported_by()));
    assert!(exported_by().contains(env!("CARGO_PKG_VERSION")));
    // The exported page reads back equal, ids included (import keeps them; the library
    // replaces them).
    assert_eq!(import_value(&v).expect("valid"), page);
}

#[test]
fn export_file_names_are_safe() {
    assert_eq!(
        default_export_file_name("CPU / GPU: load?"),
        "CPU GPU load.nexuspage"
    );
    assert_eq!(default_export_file_name(""), "page.nexuspage");
    assert_eq!(
        default_export_file_name("../../etc/passwd"),
        "etc passwd.nexuspage"
    );
    assert_eq!(default_export_file_name("..\\..\\x"), "x.nexuspage");
    let long = default_export_file_name(&"a".repeat(500));
    assert_eq!(long.len(), 64 + ".nexuspage".len());
    assert_eq!(
        with_page_extension(PathBuf::from("/tmp/mine")),
        PathBuf::from("/tmp/mine.nexuspage")
    );
    assert_eq!(
        with_page_extension(PathBuf::from("/tmp/mine.json")),
        PathBuf::from("/tmp/mine.json")
    );
}

#[test]
fn import_titles_take_the_next_free_number() {
    assert_eq!(import_title("CPU", &[]), "CPU");
    assert_eq!(import_title("CPU", &["CPU"]), "CPU (2)");
    assert_eq!(import_title("CPU", &["CPU", "CPU (2)"]), "CPU (3)");
    assert_eq!(import_title("  ", &[]), "Imported page");
    let long = "x".repeat(MAX_TEXT_CHARS);
    let t = import_title(&long, &[long.as_str()]);
    assert!(t.ends_with(" (2)"));
    assert_eq!(t.chars().count(), MAX_TEXT_CHARS);
}

// ----- One failing fixture per validation rule -----------------------------------------

#[test]
fn rule1_size_cap() {
    let big = vec![b' '; MAX_PAGE_BYTES as usize + 1];
    assert_eq!(import_page_bytes(&big, &reg()), Err(ImportError::TooLarge));

    let dir = tmp_dir("size");
    fs::create_dir_all(&dir).unwrap();
    let over = dir.join("over.nexuspage");
    fs::write(&over, &big).unwrap();
    assert_eq!(read_import_file(&over, &reg()), Err(ImportError::TooLarge));
    // A valid page padded to exactly the cap still imports.
    let mut at_cap = export_page_bytes(&perf_page()).unwrap();
    at_cap.resize(MAX_PAGE_BYTES as usize, b' ');
    let ok = dir.join("cap.nexuspage");
    fs::write(&ok, &at_cap).unwrap();
    assert!(read_import_file(&ok, &reg()).is_ok());
    assert!(matches!(
        read_import_file(&dir.join("missing.nexuspage"), &reg()),
        Err(ImportError::Io(_))
    ));
    let _ = fs::remove_dir_all(&dir);
}

/// A source that never ends (a file that keeps growing) stops at the cap plus one byte.
#[cfg(unix)]
#[test]
fn rule1_endless_source_stops_at_the_cap() {
    assert_eq!(
        read_import_file(Path::new("/dev/zero"), &reg()),
        Err(ImportError::TooLarge)
    );
}

#[test]
fn rule2_utf8_and_json() {
    for bad in [
        &b"\xff\xfe"[..],
        b"",
        b"hello",
        b"{\"format\":",
        b"[1,2",
        b"\x00",
    ] {
        assert_eq!(
            import_page_bytes(bad, &reg()),
            Err(ImportError::NotJson),
            "{bad:?}"
        );
    }
    // A number outside f64 is not valid JSON for the parser.
    let mut v = base_value();
    v["page"]["rows"] = json!([]);
    let text = String::from_utf8(bytes_of(&v))
        .unwrap()
        .replace("\"rows\":[]", "\"rows\":[], \"x\": 1e400");
    assert!(import_page_bytes(text.as_bytes(), &reg()).is_err());
}

#[test]
fn rule3_format() {
    for fmt in [json!("other"), json!(null), json!(1), json!("Nexus.Page")] {
        let mut v = base_value();
        v["format"] = fmt;
        assert_eq!(import_value(&v), Err(ImportError::WrongFormat));
    }
    let mut v = base_value();
    v.as_object_mut().unwrap().remove("format");
    assert_eq!(import_value(&v), Err(ImportError::WrongFormat));
    assert_eq!(
        import_page_bytes(b"[]", &reg()),
        Err(ImportError::WrongFormat)
    );
    assert_eq!(
        import_page_bytes(b"{}", &reg()),
        Err(ImportError::WrongFormat)
    );
}

#[test]
fn rule4_version() {
    for ver in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!(1.0),
        json!("1"),
        json!(null),
    ] {
        let mut v = base_value();
        v["version"] = ver.clone();
        assert_eq!(import_value(&v), Err(ImportError::BadVersion), "{ver}");
    }
    let mut v = base_value();
    v.as_object_mut().unwrap().remove("version");
    assert_eq!(import_value(&v), Err(ImportError::BadVersion));
    // A newer file is refused with the plain message even when its page data no longer
    // fits this version's types.
    let newer = json!({ "format": "nexus.page", "version": 2, "page": "x" });
    let err = import_value(&newer).unwrap_err();
    assert_eq!(err, ImportError::NewerVersion);
    assert_eq!(err.to_string(), "This page needs a newer Nexus.");
    for ver in [json!(2), json!(u64::from(u32::MAX) + 1), json!(u64::MAX)] {
        let mut v = base_value();
        v["version"] = ver;
        assert_eq!(import_value(&v), Err(ImportError::NewerVersion));
    }
}

#[test]
fn rule5_typed_parse() {
    for page in [json!("x"), json!(7), json!(null), json!({ "rows": "x" })] {
        let mut v = base_value();
        v["page"] = page.clone();
        assert!(
            matches!(import_value(&v), Err(ImportError::Invalid(_))),
            "{page}"
        );
    }
    let mut v = base_value();
    v.as_object_mut().unwrap().remove("page");
    assert!(matches!(import_value(&v), Err(ImportError::Invalid(_))));
    let mut v = base_value();
    v["page"]["rows"][0]["columns"][0]["weight"] = json!(300);
    assert!(matches!(import_value(&v), Err(ImportError::Invalid(_))));
}

#[test]
fn rule6_structure_limits() {
    let tiles_row = |cols: usize, secs: usize, tiles: usize| Row {
        columns: (0..cols)
            .map(|_| crate::pages::model::Column {
                sections: (0..secs)
                    .map(|_| crate::pages::model::Section {
                        tiles: (0..tiles).map(|_| Tile::default()).collect(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let page = |rows: Vec<Row>| Page {
        title: "T".into(),
        rows,
        ..Default::default()
    };
    assert_invalid(
        import_raw_page(&page((0..33).map(|_| Row::default()).collect())),
        "rows",
    );
    assert_invalid(import_raw_page(&page(vec![tiles_row(7, 0, 0)])), "columns");
    assert_invalid(import_raw_page(&page(vec![tiles_row(1, 9, 0)])), "sections");
    assert_invalid(
        import_raw_page(&page(vec![tiles_row(1, 1, 9)])),
        "tiles in a section",
    );
    // 9 rows of 8 tiles: each section is within its limit, the page is not.
    assert_invalid(
        import_raw_page(&page((0..9).map(|_| tiles_row(1, 1, 8)).collect())),
        "more than 64 tiles",
    );
    let mut p = page(vec![tiles_row(1, 1, 1)]);
    first_tile_mut(&mut p).bindings = (0..65).map(|_| SensorBinding::default()).collect();
    assert_invalid(import_raw_page(&p), "bindings");
    for w in [0u8, 13] {
        let mut p = page(vec![tiles_row(1, 0, 0)]);
        p.rows[0].columns[0].weight = w;
        assert_invalid(import_raw_page(&p), "weight");
    }
    // Duplicate node ids are refused, as for a local file.
    let mut v = base_value();
    let id = v["page"]["rows"][0]["id"].clone();
    v["page"]["rows"][1]["id"] = id;
    assert_invalid(import_value(&v), "duplicate node id");
}

#[test]
fn rule7_strings() {
    let long = "x".repeat(MAX_TEXT_CHARS + 1);
    let mut p = perf_page();
    p.title = long.clone();
    assert_invalid(import_raw_page(&p), "page title");
    let mut p = perf_page();
    p.rows.insert(
        0,
        Row {
            kind: RowKind::Title { text: long.clone() },
            ..Default::default()
        },
    );
    assert_invalid(import_raw_page(&p), "row title");
    let mut p = perf_page();
    first_tile_mut(&mut p).title = long.clone();
    assert_invalid(import_raw_page(&p), "tile title");
    let mut p = perf_page();
    first_tile_mut(&mut p).bindings[0].label = Some(long.clone());
    assert_invalid(import_raw_page(&p), "binding label");
    let mut p = perf_page();
    p.icon = Some(long.clone());
    assert_invalid(import_raw_page(&p), "page icon");
    let mut p = perf_page();
    p.template = Some(TemplateId(long.clone()));
    assert_invalid(import_raw_page(&p), "page template");

    let with_selector = |sel: SensorSelector| {
        let mut p = perf_page();
        first_tile_mut(&mut p).bindings[0].selector = sel;
        import_raw_page(&p)
    };
    let pat = |expr: String| with_selector(SensorSelector::Pattern { expr });
    assert!(matches!(
        pat(format!("a/{}/c", "x".repeat(257))),
        Err(ImportError::Invalid(_))
    ));
    assert!(matches!(
        pat(format!("a/b/c{}", " !a/b/c".repeat(9))),
        Err(ImportError::Invalid(_))
    ));
    for path in [
        "a/b",
        "a//c",
        "",
        "a/b/c/d",
        &format!("a/b/{}", "c".repeat(300)),
    ] {
        assert_invalid(
            with_selector(SensorSelector::Exact {
                path: path.to_string(),
            }),
            "bad sensor path",
        );
    }
}

#[test]
fn rule8_numbers() {
    let mut p = perf_page();
    first_tile_mut(&mut p).face_config.range = Some(RangeConfig {
        auto: false,
        from: 10.0,
        to: 10.0,
    });
    assert_invalid(import_raw_page(&p), "range from");
    let mut p = perf_page();
    first_tile_mut(&mut p).min_update_ms = 60_001;
    assert_invalid(import_raw_page(&p), "minUpdateMs");
    // A fixed range with from below to passes; an automatic one may hold any finite pair.
    let mut p = perf_page();
    first_tile_mut(&mut p).face_config.range = Some(RangeConfig {
        auto: true,
        from: 10.0,
        to: 0.0,
    });
    assert!(import_raw_page(&p).is_ok());
}

#[test]
fn rule9_nesting() {
    let mut p = perf_page();
    let t = first_tile_mut(&mut p);
    t.face = FaceId("grid".into());
    t.face_config.nested_face = Some(FaceId("grid".into()));
    assert_invalid(import_raw_page(&p), "cannot be nested");
}

#[test]
fn rule10_unknown_faces_sensors_and_fields_pass() {
    let mut v = base_value();
    v["page"]["rows"][0]["columns"][0]["sections"][0]["tiles"][0]["face"] = json!("hologram");
    v["page"]["rows"][0]["columns"][0]["sections"][0]["tiles"][0]["bindings"][0]["selector"] =
        json!({ "type": "exact", "path": "quantum/qpu0/qubits" });
    v["page"]["futureField"] = json!({ "a": 1 });
    v["futureEnvelopeField"] = json!(true);
    let page = import_value(&v).expect("unknown face and sensor are accepted");
    assert_eq!(first_tile_mut(&mut page.clone()).face.0, "hologram");
}

// ----- Through the page library ----------------------------------------------------------

#[test]
fn export_import_round_trip_through_the_library() {
    let dir = tmp_dir("roundtrip");
    let mut lib = boot(&dir, true);
    let pid = lib
        .add_page(&TemplateId(PERFORMANCE_TEMPLATE_ID.into()), &reg())
        .expect("add");
    let original = lib.page(&pid).cloned().expect("saved");

    // Export the saved page to a file, delete the page, import the file.
    let file = dir.join("perf.nexuspage");
    write_export(&file, &export_page_bytes(&original).unwrap()).expect("write");
    lib.delete(&pid).expect("delete");
    let parsed = read_import_file(&file, &reg()).expect("valid file");
    let new_id = lib.import_page(parsed.clone(), &reg()).expect("import");
    lib.check_invariants().unwrap();
    let imported = lib.page(&new_id).cloned().expect("imported");

    assert_eq!(normalized(&imported), normalized(&original));
    assert_eq!(imported.title, original.title, "no clash after the delete");
    assert_ne!(new_id, pid);
    let old_ids: HashSet<String> = all_node_ids(&original).into_iter().collect();
    let new_ids = all_node_ids(&imported);
    assert!(!new_ids.is_empty());
    assert!(
        new_ids.iter().all(|i| !old_ids.contains(i)),
        "every id is new"
    );
    let unique: HashSet<&String> = new_ids.iter().collect();
    assert_eq!(unique.len(), new_ids.len(), "new ids are distinct");
    assert_eq!(lib.index().order.last(), Some(&new_id), "added at the end");

    // A second import of the same file gets the title suffix.
    let again = lib.import_page(parsed, &reg()).expect("import again");
    let again_page = lib.page(&again).cloned().unwrap();
    assert_eq!(again_page.title, format!("{} (2)", original.title));
    assert_eq!(normalized(&again_page), normalized(&original));

    // Both survive a restart, file and index together.
    let lib2 = boot(&dir, true);
    assert_eq!(lib2.page(&new_id), Some(&imported));
    assert_eq!(lib2.page(&again), Some(&again_page));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn import_drops_an_unknown_template_and_keeps_a_known_one() {
    let dir = tmp_dir("tpl");
    let mut lib = boot(&dir, false);
    let mut p = perf_page();
    let id = lib.import_page(p.clone(), &reg()).unwrap();
    assert_eq!(lib.page(&id).unwrap().template, p.template);
    p.template = Some(TemplateId("builtin.future".into()));
    p.template_revision = 4;
    let id = lib.import_page(p, &reg()).unwrap();
    assert_eq!(lib.page(&id).unwrap().template, None);
    assert_eq!(lib.page(&id).unwrap().template_revision, 0);
}

/// Spec test plan, scripted step 3 at the library level: every bad fixture fails, the app
/// path never reaches the library, and the page list, `index.json` and the folder are
/// unchanged.
#[test]
fn bad_files_never_change_the_page_list() {
    let dir = tmp_dir("bad");
    let mut lib = boot(&dir, true);
    lib.add_page(&TemplateId(PERFORMANCE_TEMPLATE_ID.into()), &reg())
        .unwrap();
    let pages_dir = lib.dir().to_path_buf();
    let listing = |d: &Path| {
        let mut v: Vec<String> = fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    };
    let before = (
        lib.entries(),
        fs::read(pages_dir.join(INDEX_FILE)).unwrap(),
        listing(&pages_dir),
    );

    // Outside the pages folder, so the listing compares only the page files.
    let fixtures_dir = tmp_dir("bad_fixtures");
    fs::create_dir_all(&fixtures_dir).unwrap();
    let mut newer = base_value();
    newer["version"] = json!(2);
    let mut bad_weight = base_value();
    bad_weight["page"]["rows"][0]["columns"][0]["weight"] = json!(0);
    let fixtures: Vec<(&str, Vec<u8>)> = vec![
        ("huge", vec![b'{'; MAX_PAGE_BYTES as usize + 1]),
        ("binary", vec![0xff, 0x00, 0x13]),
        ("empty-object", b"{}".to_vec()),
        (
            "wrong-format",
            br#"{"format":"x","version":1,"page":{}}"#.to_vec(),
        ),
        ("newer", bytes_of(&newer)),
        ("bad-weight", bytes_of(&bad_weight)),
    ];
    for (name, bytes) in fixtures {
        let path = fixtures_dir.join(format!("{name}.nexuspage"));
        fs::write(&path, bytes).unwrap();
        // The app's import path: read and check, and only a good page reaches the library.
        match read_import_file(&path, &reg()) {
            Ok(page) => panic!("{name} imported: {}", page.title),
            Err(e) => assert!(!e.to_string().is_empty()),
        }
    }
    assert_eq!(
        before,
        (
            lib.entries(),
            fs::read(pages_dir.join(INDEX_FILE)).unwrap(),
            listing(&pages_dir),
        )
    );
    lib.check_invariants().unwrap();
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&fixtures_dir);
}

// ----- Deterministic fuzz ----------------------------------------------------------------

/// xorshift64*: a small fixed-seed PRNG, so every run feeds the same inputs.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

const FUZZ_SEED: u64 = 0x005E_ED0F_9A6E_u64;
const FUZZ_RANDOM_BYTES: usize = 3_000;
const FUZZ_BYTE_MUTANTS: usize = 3_000;
const FUZZ_VALUE_MUTANTS: usize = 3_000;

fn random_value(rng: &mut Rng, depth: u32) -> Value {
    match rng.below(if depth > 3 { 7 } else { 9 }) {
        0 => Value::Null,
        1 => Value::Bool(rng.below(2) == 0),
        2 => json!(rng.next() as i64),
        3 => json!(f64::from_bits(rng.next()).clamp(-1e300, 1e300)),
        4 => json!(
            [
                "",
                "x",
                "line",
                "grid",
                "cpu/total/utilization",
                "network/*/rx_bps !network/lo/*",
                "ä/日本/🙂",
                "a/b/c d"
            ][rng.below(8)]
        ),
        5 => Value::String("é".repeat(rng.below(300))),
        6 => json!(rng.below(20)),
        7 => Value::Array(
            (0..rng.below(4))
                .map(|_| random_value(rng, depth + 1))
                .collect(),
        ),
        _ => {
            let keys = [
                "id", "type", "rows", "columns", "weight", "tiles", "face", "path", "expr", "from",
                "to", "auto",
            ];
            Value::Object(
                (0..rng.below(4))
                    .map(|_| {
                        (
                            keys[rng.below(keys.len())].to_string(),
                            random_value(rng, depth + 1),
                        )
                    })
                    .collect(),
            )
        }
    }
}

/// Replaces one random node of `v` (any depth) with a random value.
fn mutate_value(v: &mut Value, rng: &mut Rng) {
    let mut cur = v;
    loop {
        let stop = rng.below(4) == 0;
        let next_index = match cur {
            Value::Array(a) if !a.is_empty() && !stop => Some(rng.below(a.len())),
            Value::Object(o) if !o.is_empty() && !stop => Some(rng.below(o.len())),
            _ => None,
        };
        match (cur, next_index) {
            (Value::Array(a), Some(i)) => cur = &mut a[i],
            (Value::Object(o), Some(i)) => {
                let key = o.keys().nth(i).cloned().unwrap();
                cur = o.get_mut(&key).unwrap();
            }
            (slot, _) => {
                *slot = random_value(rng, 0);
                return;
            }
        }
    }
}

fn mutate_bytes(base: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut b = base.to_vec();
    for _ in 0..=rng.below(4) {
        let len = b.len();
        match rng.below(5) {
            0 if len > 0 => {
                let i = rng.below(len);
                b[i] ^= 1 << rng.below(8);
            }
            1 if len > 0 => {
                let i = rng.below(len);
                let n = rng.below(16).min(len - i);
                b.drain(i..i + n);
            }
            2 => {
                let i = rng.below(len + 1);
                let byte = [
                    b'{', b'}', b'[', b']', b'"', b',', b':', b'0', b'\\', 0xc3, 0xff,
                ][rng.below(11)];
                b.insert(i, byte);
            }
            3 if len > 0 => b.truncate(rng.below(len)),
            _ if len > 0 => {
                let i = rng.below(len);
                let n = rng.below(64).min(len - i);
                let chunk: Vec<u8> = b[i..i + n].to_vec();
                b.splice(i..i, chunk);
            }
            _ => {}
        }
    }
    b
}

/// An accepted input must be a page the app can save and export again.
fn check_accepted(page: &Page) {
    crate::pages::store::check_page(page, &reg()).expect("accepted page passes check_page");
    let again = import_page_bytes(&export_page_bytes(page).unwrap(), &reg())
        .expect("re-export of an accepted page imports");
    assert_eq!(&again, page);
}

#[test]
fn fuzz_import_never_panics() {
    let registry = reg();
    let mut rng = Rng(FUZZ_SEED);
    let mut outcomes: std::collections::BTreeMap<&'static str, usize> = Default::default();
    fn record(
        outcomes: &mut std::collections::BTreeMap<&'static str, usize>,
        r: &Result<Page, ImportError>,
    ) {
        let k = match r {
            Ok(_) => "ok",
            Err(ImportError::TooLarge) => "too-large",
            Err(ImportError::NotJson) => "not-json",
            Err(ImportError::WrongFormat) => "format",
            Err(ImportError::BadVersion) => "version",
            Err(ImportError::NewerVersion) => "newer",
            Err(ImportError::Invalid(_)) => "invalid",
            Err(ImportError::Io(_)) => "io",
        };
        *outcomes.entry(k).or_default() += 1;
        if let Ok(p) = r {
            check_accepted(p);
        }
    }

    for _ in 0..FUZZ_RANDOM_BYTES {
        let len = rng.below(512);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        record(&mut outcomes, &import_page_bytes(&bytes, &registry));
    }
    let base = base_value();
    let base_bytes = bytes_of(&base);
    for _ in 0..FUZZ_BYTE_MUTANTS {
        let bytes = mutate_bytes(&base_bytes, &mut rng);
        record(&mut outcomes, &import_page_bytes(&bytes, &registry));
    }
    let value_start = outcomes.clone();
    for _ in 0..FUZZ_VALUE_MUTANTS {
        let mut v = base.clone();
        for _ in 0..=rng.below(3) {
            mutate_value(&mut v, &mut rng);
        }
        record(&mut outcomes, &import_page_bytes(&bytes_of(&v), &registry));
    }
    eprintln!("fuzz outcomes (seed {FUZZ_SEED:#x}): {outcomes:?}");
    let total: usize = outcomes.values().sum();
    assert_eq!(
        total,
        FUZZ_RANDOM_BYTES + FUZZ_BYTE_MUTANTS + FUZZ_VALUE_MUTANTS
    );
    // The value mutants reach every stage past JSON: some pass, some fail the typed parse or
    // the structure checks, some break the envelope.
    let gained =
        |k: &str| outcomes.get(k).copied().unwrap_or(0) - value_start.get(k).copied().unwrap_or(0);
    assert!(gained("ok") > 0, "{outcomes:?}");
    assert!(gained("invalid") > 0, "{outcomes:?}");
    assert!(gained("format") + gained("version") > 0, "{outcomes:?}");
    assert!(
        outcomes.get("not-json").copied().unwrap_or(0) > 0,
        "{outcomes:?}"
    );
}

#[test]
fn import_error_text_is_capped_for_a_huge_sensor_path() {
    let mut p = perf_page();
    first_tile_mut(&mut p).bindings[0].selector = SensorSelector::Exact {
        path: "é".repeat(1024 * 1024 / 2 - 4096),
    };
    let err = import_raw_page(&p).expect_err("bad path");
    let text = err.to_string();
    assert!(
        text.chars().count() <= 300,
        "{} chars",
        text.chars().count()
    );
    assert!(text.contains("bad sensor path"));
}

#[test]
fn duplicate_id_message_shows_a_shortened_id() {
    let mut v = base_value();
    let long = "x".repeat(5000);
    v["page"]["rows"][0]["id"] = json!(long.clone());
    v["page"]["rows"][1]["id"] = json!(long);
    match import_value(&v) {
        Err(ImportError::Invalid(msg)) => {
            assert!(msg.starts_with("duplicate node id `"), "{msg}");
            assert!(msg.chars().count() < 100, "{msg}");
            assert!(msg.contains('…'));
        }
        other => panic!("expected Invalid, got {other:?}"),
    }
    assert_eq!(cap_notice(&"é".repeat(500)).chars().count(), 201);
}
