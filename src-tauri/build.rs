fn main() {
    // The renderer bundle is embedded with rust-embed, which needs the folder to exist at compile
    // time. Create it empty when the renderer hasn't been built (e.g. `cargo test` on a fresh
    // checkout); `/screen/:id` then answers 503 until `pnpm --dir renderer build` runs.
    let dist = std::path::Path::new("../renderer/dist");
    if !dist.exists() {
        let _ = std::fs::create_dir_all(dist);
    }
    // The style library's index (`presets/library.json`) is compiled in; an empty library when
    // it doesn't exist yet. Copied through OUT_DIR so a missing file never breaks the build.
    println!("cargo:rerun-if-changed=../presets/library.json");
    if let Ok(out) = std::env::var("OUT_DIR") {
        let text = std::fs::read_to_string("../presets/library.json")
            .unwrap_or_else(|_| "{\"styles\":[],\"presets\":[]}".to_string());
        let _ = std::fs::write(std::path::Path::new(&out).join("library.json"), text);
    }
    build_info();
    decklink();
    tauri_build::build()
}

/// The DeckLink shim (`decklink/shim/kdl.cpp`, C ABI in `kdl.h`) with the Blackmagic Desktop
/// Video SDK Include files in `decklink/sdk` (Boost license; nothing else from the SDK). It loads
/// the DeckLink API at run time, so the app builds and starts without Desktop Video. Sets the
/// `kinetra_decklink` cfg where it is built (Windows, macOS, Linux).
fn decklink() {
    println!("cargo:rerun-if-changed=decklink/shim");
    println!("cargo:rustc-check-cfg=cfg(kinetra_decklink)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let sdk = match os.as_str() {
        "windows" => "decklink/sdk/win/generated",
        "macos" => "decklink/sdk/mac",
        "linux" => "decklink/sdk/linux",
        _ => return,
    };
    let mut shim = cc::Build::new();
    shim.cpp(true)
        .file("decklink/shim/kdl.cpp")
        .include("decklink/shim")
        .include(sdk);
    match os.as_str() {
        "windows" => {
            // The interface and class ids MIDL generated (C).
            cc::Build::new()
                .file("decklink/sdk/win/generated/DeckLinkAPI_i.c")
                .compile("kinetra_decklink_ids");
            println!("cargo:rustc-link-lib=ole32");
            println!("cargo:rustc-link-lib=oleaut32");
        }
        "macos" => {
            shim.file("decklink/sdk/mac/DeckLinkAPIDispatch.cpp")
                .flag("-std=c++14");
            println!("cargo:rustc-link-lib=framework=CoreFoundation");
        }
        _ => {
            shim.file("decklink/sdk/linux/DeckLinkAPIDispatch.cpp")
                .flag("-std=c++14");
            println!("cargo:rustc-link-lib=dl");
            println!("cargo:rustc-link-lib=pthread");
        }
    }
    shim.compile("kinetra_decklink");
    println!("cargo:rustc-cfg=kinetra_decklink");
}

/// `KINETRA_CHANNEL` (stable | canary, default stable; anything else fails the build) and
/// `KINETRA_COMMIT` (short git hash, "unknown" outside a checkout) for `app_info`.
fn build_info() {
    println!("cargo:rerun-if-env-changed=KINETRA_CHANNEL");
    let channel = std::env::var("KINETRA_CHANNEL").unwrap_or_default();
    let channel = match channel.trim() {
        "" | "stable" => "stable",
        "canary" => "canary",
        other => panic!("KINETRA_CHANNEL must be \"stable\" or \"canary\", not {other:?}"),
    };
    println!("cargo:rustc-env=KINETRA_CHANNEL={channel}");

    // Remote control (core::remote) ships only where KINETRA_REMOTE=1: CI release builds leave it
    // off until kinetra-cloud's relay is live. Without the variable it is on in debug builds
    // (local dev, tests, e2e) and off in release builds. 1 | 0; anything else fails the build.
    println!("cargo:rerun-if-env-changed=KINETRA_REMOTE");
    println!("cargo:rustc-check-cfg=cfg(kinetra_remote)");
    let debug = std::env::var("PROFILE").is_ok_and(|p| p == "debug");
    let remote = match std::env::var("KINETRA_REMOTE").unwrap_or_default().trim() {
        "" => debug,
        "1" => true,
        "0" => false,
        other => panic!("KINETRA_REMOTE must be \"1\" or \"0\", not {other:?}"),
    };
    if remote {
        println!("cargo:rustc-cfg=kinetra_remote");
    }

    // Cloud backup (core::cloud::projects) likewise ships only where KINETRA_CLOUD=1: CI release
    // builds leave it off until the production API has cloud projects switched on. Same rules.
    println!("cargo:rerun-if-env-changed=KINETRA_CLOUD");
    println!("cargo:rustc-check-cfg=cfg(kinetra_cloud)");
    let cloud = match std::env::var("KINETRA_CLOUD").unwrap_or_default().trim() {
        "" => debug,
        "1" => true,
        "0" => false,
        other => panic!("KINETRA_CLOUD must be \"1\" or \"0\", not {other:?}"),
    };
    if cloud {
        println!("cargo:rustc-cfg=kinetra_cloud");
    }

    let commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=KINETRA_COMMIT={commit}");

    // The build's release date for licensing (perpetual licenses cover builds released on or
    // before `updates_until`): HEAD's commit time, so one commit always gives one date;
    // SOURCE_DATE_EPOCH wins when set; 0 outside a checkout.
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let release = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .or_else(|| {
            std::process::Command::new("git")
                .args(["log", "-1", "--format=%ct", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| String::from_utf8(o.stdout).ok())
        })
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    println!("cargo:rustc-env=KINETRA_RELEASE_DATE={release}");

    // Beta builds embed their program slug (set by CI); empty = not a beta build.
    println!("cargo:rerun-if-env-changed=KINETRA_BETA_PROGRAM");
    let beta = std::env::var("KINETRA_BETA_PROGRAM").unwrap_or_default();
    let beta = beta.trim();
    assert!(
        beta.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
        "KINETRA_BETA_PROGRAM must be a slug (a-z, 0-9, -), not {beta:?}"
    );
    println!("cargo:rustc-env=KINETRA_BETA_PROGRAM={beta}");

    // Rerun only when HEAD moves: HEAD itself (a checkout) and the ref it points to (a commit),
    // plus packed-refs (a ref that was packed). Never the whole .git folder.
    if let Some(git_dir) = git_dir() {
        let head = git_dir.join("HEAD");
        println!("cargo:rerun-if-changed={}", head.display());
        if let Ok(text) = std::fs::read_to_string(&head) {
            if let Some(r) = text.trim().strip_prefix("ref: ") {
                // A worktree keeps its HEAD here but shared refs in the common dir.
                let common = std::fs::read_to_string(git_dir.join("commondir"))
                    .map(|c| git_dir.join(c.trim()))
                    .unwrap_or_else(|_| git_dir.clone());
                for base in [&git_dir, &common] {
                    let file = base.join(r);
                    if file.exists() {
                        println!("cargo:rerun-if-changed={}", file.display());
                    }
                }
                let packed = common.join("packed-refs");
                if packed.exists() {
                    println!("cargo:rerun-if-changed={}", packed.display());
                }
            }
        }
    }
}

/// The repository's git dir (`../.git`, or where a `.git` file points for a worktree).
fn git_dir() -> Option<std::path::PathBuf> {
    let dot_git = std::path::Path::new("..").join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let dir = text.trim().strip_prefix("gitdir: ")?;
    let dir = std::path::PathBuf::from(dir);
    Some(if dir.is_absolute() {
        dir
    } else {
        std::path::Path::new("..").join(dir)
    })
}
