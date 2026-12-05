use super::*;
use std::fs;

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-usages-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

/// Looks for the usages of a file or folder of the project and waits for them.
fn find(root: &Path, target: &str, folder: bool) -> (Vec<Usage>, Vec<Usage>) {
    let job = start(Ask { target: root.join(target), folder, root: root.to_path_buf(), files: Vec::new(), walk: true, include_dirs: Vec::new() });
    while !job.finished.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (r, p) = (job.resolved.lock().unwrap().clone(), job.possible.lock().unwrap().clone());
    (r, p)
}

/// The "file:line" of each, sorted, with lines counted from 1.
fn places(root: &Path, list: &[Usage]) -> Vec<String> {
    let mut v: Vec<String> = list.iter().map(|u| format!("{}:{}", crate::explorer::relative(root, &u.hit.path), u.hit.line + 1)).collect();
    v.sort();
    v
}

#[test]
fn javascript_imports_resolve_through_tsconfig_index_files_and_endings() {
    let root = project(
        "js",
        &[
            ("tsconfig.json", "{\n // paths, with a comment and a trailing comma\n \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"@lib/*\": [\"src/*\"], }, },\n}"),
            ("src/util.ts", "export const a = 1;\n"),
            ("src/widgets/index.ts", "export const w = 1;\n"),
            (
                "src/app.ts",
                "import { a } from './util';\nimport w from './widgets';\nimport x from '@lib/util';\nconst y = require(\"./util.js\");\nexport * from \"./util\";\nimport z from './other/util';\n// see util.ts for details\nimport q from 'src/util';\n",
            ),
        ],
    );
    let (resolved, possible) = find(&root, "src/util.ts", false);
    assert_eq!(places(&root, &resolved), ["src/app.ts:1", "src/app.ts:3", "src/app.ts:4", "src/app.ts:5", "src/app.ts:8"]);
    assert_eq!(places(&root, &possible), ["src/app.ts:7"], "the name in a comment is only a possible match");
    let first = resolved.iter().find(|u| u.hit.line == 0).unwrap();
    assert_eq!(&first.hit.text[first.hit.start..first.hit.end], "./util", "the path is what's marked");
    let (resolved, _) = find(&root, "src/widgets/index.ts", false);
    assert_eq!(places(&root, &resolved), ["src/app.ts:2"], "a folder's index file is what `./widgets` means");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_file_of_the_same_name_elsewhere_is_not_a_usage() {
    let root = project("js-other", &[("a/util.ts", ""), ("b/util.ts", ""), ("a/use.ts", "import './util';\n"), ("b/use.ts", "import './util';\n")]);
    let (resolved, possible) = find(&root, "b/util.ts", false);
    assert_eq!(places(&root, &resolved), ["b/use.ts:1"]);
    assert!(possible.is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn python_imports_rust_mods_and_includes_resolve_as_their_tools_do() {
    let root = project(
        "py-rs",
        &[
            ("pkg/__init__.py", ""),
            ("pkg/helpers.py", "def f(): pass\n"),
            ("pkg/sub/__init__.py", ""),
            ("main.py", "from pkg import helpers\nimport pkg.sub\nimport os, pkg.helpers as h  # pkg.helpers again\n"),
            ("pkg/other.py", "from .helpers import f\nfrom . import helpers\n"),
            ("src/lib.rs", "mod parts;\n#[path = \"weird.rs\"]\nmod w;\npub const X: &str = include_str!(\"../data/x.txt\");\nmod missing;\n"),
            ("src/parts.rs", "pub fn p() {}\n"),
            ("src/weird.rs", ""),
            ("data/x.txt", "x"),
        ],
    );
    let (resolved, _) = find(&root, "pkg/helpers.py", false);
    assert_eq!(places(&root, &resolved), ["main.py:1", "main.py:3", "pkg/other.py:1", "pkg/other.py:2"]);
    let (resolved, _) = find(&root, "pkg/sub/__init__.py", false);
    assert_eq!(places(&root, &resolved), ["main.py:2"], "a package is its __init__.py");
    assert_eq!(places(&root, &find(&root, "src/parts.rs", false).0), ["src/lib.rs:1"]);
    assert_eq!(places(&root, &find(&root, "src/weird.rs", false).0), ["src/lib.rs:3"], "#[path] says where the module is");
    assert_eq!(places(&root, &find(&root, "data/x.txt", false).0), ["src/lib.rs:4"], "include_str! is from the file's folder");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn c_includes_look_beside_the_file_first_and_then_in_the_include_folders() {
    let root = project(
        "c",
        &[
            ("include/gfx.h", ""),
            ("src/main.c", "#include \"gfx.h\"\n#include <gfx.h>\n#  include \"../include/gfx.h\"\n#include \"missing/gfx.h\"\n"),
            ("src/shadow/gfx.h", ""),
            ("src/shadow/use.c", "#include \"gfx.h\"\n"),
        ],
    );
    let (resolved, possible) = find(&root, "include/gfx.h", false);
    assert_eq!(places(&root, &resolved), ["src/main.c:1", "src/main.c:2", "src/main.c:3"]);
    assert_eq!(places(&root, &possible), ["src/main.c:4"]);
    let (resolved, _) = find(&root, "src/shadow/gfx.h", false);
    assert_eq!(places(&root, &resolved), ["src/shadow/use.c:1"], "the file beside the source is found first");
    assert_eq!(places(&root, &find(&root, "include/gfx.h", false).0).iter().filter(|p| p.contains("shadow")).count(), 0);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn c_include_folders_come_from_compile_commands() {
    let root = project("c-cc", &[("third/lib.h", ""), ("app.c", "#include <lib.h>\n"), ("compile_commands.json", "[{\"directory\": \"ROOT\", \"command\": \"cc -Ithird -c app.c\", \"file\": \"app.c\"}]")]);
    fs::write(root.join("compile_commands.json"), format!("[{{\"directory\": {:?}, \"command\": \"cc -Ithird -c app.c\", \"file\": \"app.c\"}}]", root.to_string_lossy())).unwrap();
    assert_eq!(places(&root, &find(&root, "third/lib.h", false).0), ["app.c:1"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn php_includes_with_dir_and_psr4_classes_resolve() {
    let root = project(
        "php",
        &[
            ("composer.json", "{\"autoload\": {\"psr-4\": {\"App\\\\\": \"src/\"}}}"),
            ("lib/helpers.php", "<?php\n"),
            ("index.php", "<?php\nrequire_once __DIR__ . '/lib/helpers.php';\ninclude 'lib/helpers.php';\nrequire dirname(__FILE__) . \"/lib/helpers.php\";\ninclude __DIR__ . '/lib/nothere.php';\n"),
            ("src/Models/User.php", "<?php\nnamespace App\\Models;\nclass User {}\n"),
            ("src/Models/Post.php", "<?php\n"),
            ("src/Http/Controller.php", "<?php\nuse App\\Models\\User;\nuse App\\Models\\{Post, User as U};\nuse Vendor\\Other\\User;\n"),
            ("deep/inner/page.php", "<?php\ninclude dirname(__DIR__, 2) . '/lib/helpers.php';\n"),
        ],
    );
    let (resolved, _) = find(&root, "lib/helpers.php", false);
    assert_eq!(places(&root, &resolved), ["deep/inner/page.php:2", "index.php:2", "index.php:3", "index.php:4"]);
    let (resolved, _) = find(&root, "src/Models/User.php", false);
    assert_eq!(places(&root, &resolved), ["src/Http/Controller.php:2", "src/Http/Controller.php:3"], "Composer's PSR-4 map names the file, and a vendor's own User isn't it");
    let marked = resolved.iter().find(|u| u.hit.line == 2).unwrap();
    assert_eq!(&marked.hit.text[marked.hit.start..marked.hit.end], "User");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn twig_and_blade_templates_resolve_by_their_template_folders() {
    let root = project(
        "templates",
        &[
            ("templates/base.html.twig", ""),
            ("templates/page.html.twig", "{% extends 'base.html.twig' %}\n{{ include('base.html.twig') }}\n{% include 'other.twig' %}\n"),
            ("resources/views/partials/header.blade.php", ""),
            ("resources/views/home.blade.php", "@extends('layouts.app')\n@include('partials.header')\n@includeWhen($x, 'partials.header')\n"),
            ("app/Http/HomeController.php", "<?php\nreturn view('partials.header');\n"),
        ],
    );
    assert_eq!(places(&root, &find(&root, "templates/base.html.twig", false).0), ["templates/page.html.twig:1", "templates/page.html.twig:2"]);
    assert_eq!(places(&root, &find(&root, "resources/views/partials/header.blade.php", false).0), ["app/Http/HomeController.php:2", "resources/views/home.blade.php:2", "resources/views/home.blade.php:3"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn css_html_and_markdown_references_resolve_and_names_that_dont_are_possible() {
    let root = project(
        "web",
        &[
            ("img/logo.png", "png"),
            ("img/icon.png", "png"),
            ("css/base.css", ""),
            ("css/_vars.scss", ""),
            ("css/site.css", "@import \"base.css\";\n.a { background: url(../img/logo.png?v=2); }\n.b { background: url('data:image/png;base64,AAAA'); }\n"),
            ("css/site.scss", "@import 'vars';\n"),
            ("index.html", "<img src=\"img/logo.png\">\n<link href='css/base.css' rel=stylesheet>\n<img src=\"/img/icon.png\" srcset=\"img/logo.png 1x, img/icon.png 2x\">\n<a href=\"https://example.com/img/logo.png\">\n"),
            ("docs/guide.md", "![x](../img/logo.png)\nSee [it](<../img/logo.png> \"title\") and [no](../img/none.png).\n[ref]: ../img/icon.png\n"),
            ("README.md", "The picture logo.png is in img.\n"),
        ],
    );
    let (resolved, possible) = find(&root, "img/logo.png", false);
    assert_eq!(places(&root, &resolved), ["css/site.css:2", "docs/guide.md:1", "docs/guide.md:2", "index.html:1", "index.html:3"]);
    assert_eq!(places(&root, &possible), ["README.md:1", "index.html:4"], "a link to another site is only a possible match");
    assert_eq!(places(&root, &find(&root, "css/base.css", false).0), ["css/site.css:1", "index.html:2"]);
    assert_eq!(places(&root, &find(&root, "css/_vars.scss", false).0), ["css/site.scss:1"], "Sass leaves off the underscore and the ending");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_folders_usages_are_grouped_by_file_and_say_which_file_each_lands_on() {
    let root = project(
        "folder",
        &[
            ("img/logo.png", ""),
            ("img/icon.png", ""),
            ("img/inner.css", "a { background: url(logo.png) }\n"),
            ("index.html", "<img src=\"img/logo.png\"><img src=\"img/icon.png\">\n<img src=\"other/x.png\">\n"),
            ("docs/a.md", "![](../img/icon.png)\n[folder](../img/)\n"),
            ("README.md", "Pictures live in the img folder.\nNothing else here, imagine that.\n"),
        ],
    );
    let (resolved, possible) = find(&root, "img", true);
    assert_eq!(places(&root, &possible), ["README.md:1"], "the folder's name, or a file in it, written where nothing reaches it");
    let groups = grouped(&resolved);
    let names: Vec<String> = groups.iter().map(|(p, h)| format!("{}={}", crate::explorer::relative(&root, p), h.len())).collect();
    assert_eq!(names, ["docs/a.md=2", "index.html=2"], "what is inside the folder using the folder's own files is left out");
    let index = &groups[1].1;
    let landed: Vec<String> = index.iter().map(|u| crate::explorer::relative(&root.join("img"), u.to.as_ref().unwrap())).collect();
    assert_eq!(landed, ["logo.png", "icon.png"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn assembler_includes_go_through_the_include_folders() {
    let root = project(
        "asm",
        &[
            ("assets/sprite.bin", "bin"),
            ("assets/other.bin", "bin"),
            ("src/main.s", "\tincdir\t\"../assets/\"\n\tinclude\t\"other.i\"\nsprite:\tincbin\t\"sprite.bin\"\n\t; incbin \"sprite.bin\"\n"),
            ("src/other.i", "data:\tincbin\t\"sprite.bin\"\n\tincbin\t\"nothere.bin\"\n"),
            ("src/vasm.asm", "\tINCBIN ../assets/sprite.bin\n\tINCBIN\tdata:sprite.bin\n"),
            ("src/ca65.s", "\t.incbin \"../assets/sprite.bin\", 0, 16\n\t.include \"main.s\"\n"),
            ("src/dasm.a", "    INCLUDE \"../assets/sprite.bin\"\n    incdir \"..\\assets\"\n"),
        ],
    );
    let (resolved, possible) = find(&root, "assets/sprite.bin", false);
    assert_eq!(places(&root, &resolved), ["src/ca65.s:1", "src/dasm.a:1", "src/main.s:3", "src/other.i:1", "src/vasm.asm:1", "src/vasm.asm:2"]);
    assert_eq!(places(&root, &possible), ["src/main.s:4"], "a commented-out line is a possible match, not a usage");
    assert_eq!(places(&root, &find(&root, "src/other.i", false).0), ["src/main.s:2"]);
    // The folder itself is used by the INCDIRs that name it.
    let (resolved, _) = find(&root, "assets", true);
    assert!(places(&root, &resolved).contains(&"src/main.s:1".to_string()) && places(&root, &resolved).contains(&"src/dasm.a:2".to_string()));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_ndk_include_folder_given_by_limoniter_is_searched() {
    let root = project("ndk", &[("src/main.s", "\tinclude \"exec/types.i\"\n")]);
    let ndk = std::env::temp_dir().join(format!("limoniter-usages-ndkdir-{}", std::process::id()));
    fs::create_dir_all(ndk.join("exec")).unwrap();
    fs::write(ndk.join("exec/types.i"), "").unwrap();
    let job = start(Ask { target: ndk.join("exec/types.i"), folder: false, root: root.clone(), files: vec![root.join("src/main.s")], walk: false, include_dirs: vec![ndk.clone()] });
    while !job.finished.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(job.resolved.lock().unwrap().len(), 1);
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&ndk);
}

#[test]
fn files_git_ignores_are_not_read_and_stopping_ends_the_job() {
    let root = project("ignore", &[(".gitignore", "build/\n"), ("a.ts", ""), ("build/gen.ts", "import './a';\n"), ("src/b.ts", "import '../a';\n")]);
    let (resolved, _) = find(&root, "a.ts", false);
    assert_eq!(places(&root, &resolved), ["src/b.ts:1"]);
    let job = start(Ask { target: root.join("a.ts"), folder: false, root: root.clone(), files: Vec::new(), walk: true, include_dirs: Vec::new() });
    job.cancel.store(true, Ordering::SeqCst);
    let began = std::time::Instant::now();
    while !job.finished.load(Ordering::SeqCst) && began.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(job.finished.load(Ordering::SeqCst));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn many_files_are_read_quickly_and_only_the_ones_that_name_the_file_are_listed() {
    let mut files: Vec<(String, String)> = (0..3000).map(|n| (format!("pkg{}/m{n}.js", n % 30), format!("import x from './m{}';\nconst z = {n};\n", n + 1))).collect();
    files.push(("target/needle.js".into(), String::new()));
    files.push(("target/user.js".into(), "import n from './needle';\n".into()));
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let root = project("many", &refs);
    let began = std::time::Instant::now();
    let (resolved, possible) = find(&root, "target/needle.js", false);
    assert_eq!(places(&root, &resolved), ["target/user.js:1"]);
    assert!(possible.is_empty());
    assert!(began.elapsed().as_secs() < 10);
    let _ = fs::remove_dir_all(&root);
}
