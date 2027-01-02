// ABOUTME: Proves the image route (§3.3b, TD-35) against the real filesystem: the types and limit it
// ABOUTME: serves, every refusal, and files replaced or moved while the route is held at a step.

use std::cell::Cell;
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use tempfile::TempDir;

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\ninside";
const OUTSIDE_PNG: &[u8] = b"\x89PNG\r\n\x1a\noutside";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0jpeg";
const GIF87: &[u8] = b"GIF87a still";
const GIF89: &[u8] = b"GIF89a animated";
const WEBP: &[u8] = b"RIFF\x10\x00\x00\x00WEBPVP8 ";
const SCRIPTED_SVG: &[u8] =
    b"<svg xmlns=\"http://www.w3.org/2000/svg\">\r\n<script>alert(1)</script>\
<image href=\"https://example.com/x.png\"/></svg>\n";

/// A project folder and a folder beside it that is outside the project.
struct Fixture {
    base: TempDir,
    /// The project folder as the open project records it.
    root: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let base = tempfile::tempdir().unwrap();
        fs::create_dir_all(base.path().join("project/docs/images")).unwrap();
        fs::create_dir_all(base.path().join("outside/images")).unwrap();
        let root = base.path().join("project").canonicalize().unwrap();
        let fixture = Fixture { base, root };
        fixture.write("project/docs/images/a.png", PNG);
        fixture.write("outside/a.png", OUTSIDE_PNG);
        fixture.write("outside/images/a.png", OUTSIDE_PNG);
        fixture
    }

    /// A path in the spelling the link tools accept, which a canonical Windows path is not.
    fn path(&self, relative: &str) -> PathBuf {
        relative
            .split('/')
            .fold(self.base.path().to_path_buf(), |path, part| path.join(part))
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        fs::write(self.path(relative), bytes).unwrap();
    }

    fn load(&self, address: &str) -> ImageReply {
        load_image(&self.root, "docs/doc.md", address)
    }
}

fn served(mime: &str, bytes: &[u8]) -> ImageReply {
    ImageReply::Served {
        data_url: format!("data:{mime};base64,{}", STANDARD.encode(bytes)),
    }
}

#[cfg(unix)]
fn link_file(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[cfg(windows)]
fn link_file(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_file(target, link).unwrap();
}

#[cfg(unix)]
fn link_folder(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// A junction, which Windows lets any user make.
#[cfg(windows)]
fn link_folder(target: &Path, link: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink /J failed: {made:?}");
}

#[test]
fn image_route_serves_each_type_as_its_first_bytes_show_whatever_its_name_says() {
    let fixture = Fixture::new();
    for (bytes, mime) in [
        (PNG, "image/png"),
        (JPEG, "image/jpeg"),
        (GIF87, "image/gif"),
        (GIF89, "image/gif"),
        (WEBP, "image/webp"),
    ] {
        for name in ["plain", "wrong.svg", "wrong.jpg", "wrong.txt"] {
            fixture.write(&format!("project/docs/{name}"), bytes);
            assert_eq!(fixture.load(name), served(mime, bytes), "{mime} as {name}");
        }
    }
}

#[test]
fn image_route_serves_an_svg_with_a_script_with_its_bytes_unchanged() {
    let fixture = Fixture::new();
    for name in ["scripted.svg", "SCRIPTED2.SVG"] {
        fixture.write(&format!("project/docs/{name}"), SCRIPTED_SVG);
        assert_eq!(
            fixture.load(name),
            served("image/svg+xml", SCRIPTED_SVG),
            "{name}"
        );
    }
}

#[test]
fn image_route_reports_a_file_of_no_served_type_and_a_folder_as_unreadable() {
    let fixture = Fixture::new();
    fixture.write("project/docs/text.png", b"not an image");
    fixture.write("project/docs/drawing.xml", SCRIPTED_SVG);
    fixture.write("project/docs/empty.gif", b"");
    for address in ["text.png", "drawing.xml", "empty.gif", "images"] {
        assert_eq!(fixture.load(address), ImageReply::Unreadable, "{address}");
    }
}

#[cfg(unix)]
#[test]
fn image_route_reports_a_file_it_may_not_read_and_a_pipe_as_unreadable() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    let pipe = fixture.path("project/docs/pipe.png");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    assert_eq!(fixture.load("pipe.png"), ImageReply::Unreadable);

    let locked = fixture.path("project/docs/images/a.png");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // A superuser reads the file whatever its mode says.
    if fs::File::open(&locked).is_err() {
        assert_eq!(fixture.load("images/a.png"), ImageReply::Unreadable);
    }
}

#[test]
fn image_route_reports_an_address_with_no_file_as_missing() {
    let fixture = Fixture::new();
    for address in [
        "nothing.png",
        "images/nothing.png",
        "images/a.png/below",
        "",
        "#top",
    ] {
        assert_eq!(fixture.load(address), ImageReply::Missing, "{address:?}");
    }
}

#[test]
fn image_route_reports_a_document_with_no_usable_path_as_missing() {
    let fixture = Fixture::new();
    for document in ["", "../docs/doc.md", "/docs/doc.md", "docs/\0.md"] {
        assert_eq!(
            load_image(&fixture.root, document, "images/a.png"),
            ImageReply::Missing,
            "{document:?}"
        );
    }
}

#[test]
fn image_route_resolves_an_address_from_the_documents_folder() {
    let fixture = Fixture::new();
    fixture.write("project/top.png", PNG);
    for address in ["images/a.png", "./images/./a.png", "images/../../top.png"] {
        assert_eq!(fixture.load(address), served("image/png", PNG), "{address}");
    }
    assert_eq!(
        load_image(&fixture.root, "doc.md", "docs/images/a.png"),
        served("image/png", PNG)
    );
}

#[test]
fn image_route_decodes_percent_encoding_once_after_removing_query_and_fragment() {
    let fixture = Fixture::new();
    for (name, address) in [
        ("two words.png", "two%20words.png"),
        ("café.png", "caf%C3%A9.png"),
        ("hash#1.png", "hash%231.png"),
        ("a%20b.png", "a%2520b.png"),
    ] {
        fixture.write(&format!("project/docs/images/{name}"), PNG);
        assert_eq!(
            fixture.load(&format!("images/{address}?size=2#part")),
            served("image/png", PNG),
            "{address}"
        );
    }
}

#[test]
fn image_route_refuses_a_null_byte_as_missing() {
    let fixture = Fixture::new();
    for address in ["images/a.png%00", "images/a.png\0", "images/a.png?\0"] {
        assert_eq!(fixture.load(address), ImageReply::Missing, "{address:?}");
    }
}

#[test]
fn image_route_refuses_an_absolute_path_as_missing() {
    let fixture = Fixture::new();
    let real = fixture.root.join("docs/images/a.png");
    let real = real.to_str().unwrap();
    for address in [
        real,
        "/docs/images/a.png",
        "%2Fdocs/images/a.png",
        "\\docs\\images\\a.png",
        "\\\\server\\share\\a.png",
        "//server/share/a.png",
        "C:/a.png",
        "c:a.png",
        "%43:/a.png",
    ] {
        assert_eq!(fixture.load(address), ImageReply::Missing, "{address}");
    }
}

#[test]
fn image_route_refuses_a_path_that_climbs_above_the_project_folder_as_missing() {
    let fixture = Fixture::new();
    for address in [
        "../../outside/a.png",
        "%2E%2E/%2E%2E/outside/a.png",
        "..%2F..%2Foutside%2Fa.png",
        "images/../../../outside/a.png",
        // Climbing out and back in is still climbing above the project folder.
        "../../project/docs/images/a.png",
    ] {
        assert_eq!(fixture.load(address), ImageReply::Missing, "{address}");
    }
}

#[test]
fn image_route_refuses_a_link_to_an_outside_file_as_missing() {
    let fixture = Fixture::new();
    link_file(
        &fixture.path("outside/a.png"),
        &fixture.path("project/docs/link.png"),
    );
    assert_eq!(fixture.load("link.png"), ImageReply::Missing);
}

#[test]
fn image_route_refuses_a_link_to_an_outside_folder_as_missing() {
    let fixture = Fixture::new();
    link_folder(
        &fixture.path("outside"),
        &fixture.path("project/docs/linked"),
    );
    assert_eq!(fixture.load("linked/a.png"), ImageReply::Missing);
}

#[cfg(windows)]
#[test]
fn image_route_refuses_a_junction_to_an_outside_folder_as_missing() {
    let fixture = Fixture::new();
    // `link_folder` makes a junction on Windows.
    link_folder(
        &fixture.path("outside"),
        &fixture.path("project/docs/junction"),
    );
    assert_eq!(fixture.load("junction/images/a.png"), ImageReply::Missing);
}

#[test]
fn image_route_serves_a_link_to_a_file_inside_the_project() {
    let fixture = Fixture::new();
    link_file(
        &fixture.path("project/docs/images/a.png"),
        &fixture.path("project/docs/link.png"),
    );
    assert_eq!(fixture.load("link.png"), served("image/png", PNG));
}

#[test]
fn image_route_reports_an_address_with_a_scheme_as_unreadable() {
    let fixture = Fixture::new();
    let data = format!("data:image/png;base64,{}", STANDARD.encode(PNG));
    for address in [
        data.as_str(),
        "file:///etc/passwd",
        "mailto:someone@example.com",
        "x-app.v1+a:images/a.png",
        "HTTPS://example.com/a.png",
    ] {
        assert_eq!(fixture.load(address), ImageReply::Unreadable, "{address}");
    }
}

#[test]
fn image_route_refuses_a_web_address_without_a_network_request() {
    let fixture = Fixture::new();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let host = server.local_addr().unwrap();

    for (address, reply) in [
        (format!("http://{host}/a.png"), ImageReply::Unreadable),
        (format!("https://{host}/a.png"), ImageReply::Unreadable),
        (format!("//{host}/a.png"), ImageReply::Missing),
    ] {
        assert_eq!(fixture.load(&address), reply, "{address}");
    }

    // A connection made while the route ran would already be waiting to be accepted.
    let waiting = server.accept().map(|_| ()).map_err(|error| error.kind());
    assert_eq!(waiting, Err(std::io::ErrorKind::WouldBlock));
}

#[test]
fn image_route_serves_a_file_of_exactly_the_limit() {
    assert_eq!(MAX_IMAGE_BYTES, 20_971_520);
    let fixture = Fixture::new();
    let mut bytes = PNG.to_vec();
    bytes.resize(20_971_520, 7);
    fixture.write("project/docs/limit.png", &bytes);
    // Not `assert_eq!`, which would print the whole image on failure.
    assert!(fixture.load("limit.png") == served("image/png", &bytes));
}

#[test]
fn image_route_returns_no_data_of_a_file_one_byte_over_the_limit() {
    let fixture = Fixture::new();
    let mut bytes = PNG.to_vec();
    bytes.resize(20_971_521, 7);
    fixture.write("project/docs/over.png", &bytes);
    assert_eq!(fixture.load("over.png"), ImageReply::TooLarge);
}

#[test]
fn image_route_stops_at_the_limit_when_the_file_grows_after_its_size_is_checked() {
    let fixture = Fixture::new();
    let path = fixture.path("project/docs/images/a.png");
    let reply = load_image_with(
        &fixture.root,
        "docs/doc.md",
        "images/a.png",
        &mut |step| {
            if step == RouteStep::SizeChecked {
                let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
                file.set_len(MAX_IMAGE_BYTES + 1).unwrap();
            }
        },
        &open_file_location,
    );
    assert_eq!(reply, ImageReply::TooLarge);
}

/// Loads `docs/images/a.png`, replacing something with a link once the path has been checked, and
/// returns the reply and whether the route went on to read the file.
fn load_replacing_after_the_check(
    fixture: &Fixture,
    replace: impl Fn(&Fixture),
) -> (ImageReply, bool) {
    let read = Cell::new(false);
    let mut replaced = false;
    let reply = load_image_with(
        &fixture.root,
        "docs/doc.md",
        "images/a.png",
        &mut |step| match step {
            RouteStep::PathChecked => {
                replace(fixture);
                replaced = true;
            }
            RouteStep::LocationChecked => read.set(true),
            _ => {}
        },
        &open_file_location,
    );
    assert!(replaced, "the route never reached the step the test holds");
    (reply, read.get())
}

#[test]
fn image_route_refuses_a_folder_replaced_by_an_outside_link_after_the_check() {
    let fixture = Fixture::new();
    let outcome = load_replacing_after_the_check(&fixture, |fixture| {
        let folder = fixture.path("project/docs/images");
        fs::rename(&folder, fixture.path("project/docs/moved")).unwrap();
        link_folder(&fixture.path("outside/images"), &folder);
    });
    assert_eq!(outcome, (ImageReply::Missing, false));
}

#[test]
fn image_route_refuses_the_file_replaced_by_an_outside_link_after_the_check() {
    let fixture = Fixture::new();
    let outcome = load_replacing_after_the_check(&fixture, |fixture| {
        let file = fixture.path("project/docs/images/a.png");
        fs::remove_file(&file).unwrap();
        link_file(&fixture.path("outside/a.png"), &file);
    });
    assert_eq!(outcome, (ImageReply::Missing, false));
}

#[test]
fn image_route_refuses_the_project_folder_replaced_by_an_outside_link_after_the_check() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.path("outside/docs/images")).unwrap();
    fixture.write("outside/docs/images/a.png", OUTSIDE_PNG);
    let outcome = load_replacing_after_the_check(&fixture, |fixture| {
        let project = fixture.path("project");
        fs::rename(&project, fixture.path("moved")).unwrap();
        link_folder(&fixture.path("outside"), &project);
    });
    assert_eq!(outcome, (ImageReply::Missing, false));
}

/// Loads `docs/images/a.png`, moving it out of the project when the route reaches `at`.
fn load_moving_out_at(fixture: &Fixture, at: RouteStep) -> ImageReply {
    let mut moved = false;
    let reply = load_image_with(
        &fixture.root,
        "docs/doc.md",
        "images/a.png",
        &mut |step| {
            if step == at {
                fs::rename(
                    fixture.path("project/docs/images/a.png"),
                    fixture.path("outside/taken.png"),
                )
                .unwrap();
                moved = true;
            }
        },
        &open_file_location,
    );
    assert!(moved, "the route never reached {at:?}");
    reply
}

#[test]
fn image_route_refuses_a_file_moved_out_after_it_is_opened() {
    let fixture = Fixture::new();
    assert_eq!(
        load_moving_out_at(&fixture, RouteStep::Opened),
        ImageReply::Missing
    );
}

#[test]
fn image_route_discards_a_file_moved_out_before_the_last_check() {
    let fixture = Fixture::new();
    assert_eq!(
        load_moving_out_at(&fixture, RouteStep::ImageRead),
        ImageReply::Missing
    );
}

#[test]
fn image_route_refuses_a_file_deleted_after_it_is_opened() {
    let fixture = Fixture::new();
    let reply = load_image_with(
        &fixture.root,
        "docs/doc.md",
        "images/a.png",
        &mut |step| {
            if step == RouteStep::Opened {
                fs::remove_file(fixture.path("project/docs/images/a.png")).unwrap();
            }
        },
        &open_file_location,
    );
    // Linux names no place for a deleted file. Another system may still name its old one, and the
    // file is then served as the project's own.
    if cfg!(target_os = "linux") {
        assert_eq!(reply, ImageReply::Missing);
    } else {
        assert!(reply == ImageReply::Missing || reply == served("image/png", PNG));
    }
}

#[test]
fn image_route_reports_missing_when_the_system_cannot_say_where_the_open_file_is() {
    let fixture = Fixture::new();
    // The first answer is the check before reading, and the second is the last check.
    for failing in [1, 2] {
        let asked = Cell::new(0);
        let read = Cell::new(false);
        let reply = load_image_with(
            &fixture.root,
            "docs/doc.md",
            "images/a.png",
            &mut |step| {
                if step == RouteStep::LocationChecked {
                    read.set(true);
                }
            },
            &|file| {
                asked.set(asked.get() + 1);
                if asked.get() == failing {
                    Err(std::io::Error::other("no location"))
                } else {
                    open_file_location(file)
                }
            },
        );
        assert_eq!(reply, ImageReply::Missing, "answer {failing}");
        assert_eq!(read.get(), failing == 2, "answer {failing}");
    }
}

/// Temporary: times a reply at the limit for the pull request, and is removed once read.
#[test]
fn temporary_time_a_reply_at_the_limit() {
    use std::io::Write as _;

    let fixture = Fixture::new();
    let mut bytes = PNG.to_vec();
    bytes.resize(20_971_520, 7);
    fixture.write("project/docs/limit.png", &bytes);
    let mut millis: Vec<u128> = (0..7)
        .map(|_| {
            let started = std::time::Instant::now();
            let json = serde_json::to_string(&fixture.load("limit.png")).unwrap();
            assert!(json.len() > 27_000_000);
            started.elapsed().as_millis()
        })
        .collect();
    millis.sort_unstable();
    // Written to the handle itself, which the test harness does not capture.
    writeln!(
        std::io::stderr(),
        "IMAGE-REPLY-TIMING os={} sorted_ms={millis:?}",
        std::env::consts::OS
    )
    .unwrap();
}

#[test]
fn image_reply_crosses_ipc_as_an_outcome_and_a_data_url() {
    for (reply, json) in [
        (
            served("image/png", b"x"),
            r#"{"outcome":"served","dataUrl":"data:image/png;base64,eA=="}"#,
        ),
        (ImageReply::Missing, r#"{"outcome":"missing"}"#),
        (ImageReply::Unreadable, r#"{"outcome":"unreadable"}"#),
        (ImageReply::TooLarge, r#"{"outcome":"too_large"}"#),
    ] {
        assert_eq!(serde_json::to_string(&reply).unwrap(), json);
    }
}
