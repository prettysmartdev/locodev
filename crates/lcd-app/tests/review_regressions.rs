use lcd_app::EnvironmentContext;
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::UnixListener,
    path::Path,
};

const SOURCE: &str = "schema=1\nname='review'\ndefault_variant='dev'\n[variants.dev]\na='dev'\n[repos.a]\npath='a'\n[repos.a.variants.dev]\ncommand={argv=['sleep','60']}\n";

fn connect_live(
    first: &EnvironmentContext,
    file: &Path,
    cwd: &Path,
) -> anyhow::Result<EnvironmentContext> {
    let socket = first.engine().socket();
    let listener = UnixListener::bind(&socket).unwrap();
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let mut request = String::new();
        stream.read_to_string(&mut request).unwrap();
        stream.write_all(b"ready").unwrap();
    });
    let result = EnvironmentContext::connect(file, cwd, first.engine().home.clone(), None);
    worker.join().unwrap();
    fs::remove_file(socket).unwrap();
    result
}

#[test]
fn reconnect_respects_checkout_and_preserves_outside_recovery() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    for path in ["one/a", "two/a", "one/nested/a", "outside"] {
        fs::create_dir_all(root.join(path)).unwrap();
    }
    let file = root.join("profile.toml");
    fs::write(&file, SOURCE).unwrap();
    let first =
        EnvironmentContext::resolve(&file, &root.join("one/a"), root.join("home"), None).unwrap();
    first.engine().save_generation().unwrap();
    let second = connect_live(&first, &file, &root.join("two/a")).unwrap();
    assert_eq!(second.engine().root, root.join("two"));
    assert_eq!(
        connect_live(&first, &file, &root.join("one/nested/a"))
            .unwrap()
            .engine()
            .root,
        root.join("one/nested")
    );
    std::os::unix::fs::symlink(root.join("one/a"), root.join("alias")).unwrap();
    assert_eq!(
        connect_live(&first, &file, &root.join("alias"))
            .unwrap()
            .engine()
            .key,
        first.engine().key
    );
    fs::create_dir_all(root.join("one/a/nested/a")).unwrap();
    assert!(connect_live(&first, &file, &root.join("one/a/nested/a")).is_err());
    // A newly edited profile may map a checkout absent from the frozen snapshot.
    fs::create_dir(root.join("two/b")).unwrap();
    fs::write(
        &file,
        SOURCE
            .replace("\na=", "\nb=")
            .replace("repos.a", "repos.b")
            .replace("path='a'", "path='b'"),
    )
    .unwrap();
    assert_eq!(
        connect_live(&first, &file, &root.join("two/b"))
            .unwrap()
            .engine()
            .root,
        root.join("two")
    );
    fs::write(&file, SOURCE).unwrap();
    for invalid in [true, false] {
        if invalid {
            fs::write(&file, "invalid source").unwrap();
        } else {
            fs::remove_file(&file).unwrap();
        }
        assert!(connect_live(&first, &file, &root.join("two/a")).is_err());
        assert_eq!(
            connect_live(&first, &file, &root.join("outside"))
                .unwrap()
                .engine()
                .key,
            first.engine().key
        );
        assert_eq!(
            connect_live(&first, &file, &root.join("one/a"))
                .unwrap()
                .engine()
                .key,
            first.engine().key
        );
    }
}

#[test]
fn doctor_checks_shared_artifact_prerequisites_once_but_not_presence_only() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for name in ["a", "b", "schemas", "presence"] {
        fs::create_dir(root.join(name)).unwrap();
    }
    let source = SOURCE.replace("a='dev'", "a='dev'\nb='dev'")
        + r#"
requires_build={schemas='client'}
requires_present=['presence']
[repos.b]
path='b'
[repos.b.variants.dev]
command={argv=['true']}
requires_build={schemas='client'}
[repos.schemas]
path='schemas'
prerequisites=[{argv=['sh','-c','echo checked >> checks; test -f available']}]
artifacts={client=[{argv=['sh','-c','touch must-not-build']}]}
[repos.presence]
path='presence'
prerequisites=[{argv=['sh','-c','touch must-not-check; exit 1']}]
"#;
    let file = root.join("profile.toml");
    fs::write(&file, source).unwrap();
    let context =
        EnvironmentContext::resolve(&file, &root.join("a"), root.join("home"), None).unwrap();
    let error = context.engine().probe(true, |_| {}).unwrap_err();
    assert!(error.to_string().contains("schemas prerequisite 1"));
    assert_eq!(
        fs::read_to_string(root.join("schemas/checks")).unwrap(),
        "checked\n"
    );
    fs::write(root.join("schemas/available"), "").unwrap();
    context.engine().probe(true, |_| {}).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("schemas/checks")).unwrap(),
        "checked\nchecked\n"
    );
    assert!(!root.join("schemas/must-not-build").exists());
    assert!(!root.join("presence/must-not-check").exists());
}
