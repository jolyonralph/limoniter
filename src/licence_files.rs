//! "Add a .gitignore" and "Add a licence": the templates, and putting them together. The licence texts are the
//! official ones, word for word (in `data/licences`; MIT, the BSD pair and ISC are short enough to be here), with the
//! year and the name filled in where a licence has a place for them. The .gitignore templates are short ones written
//! for Limoniter, for the common languages and tools. The window is `assets_host`.

pub struct Licence {
    pub spdx: &'static str,
    pub name: &'static str,
    /// One line to help choose.
    pub summary: &'static str,
    text: &'static str,
    /// Has a place for the year and the name.
    pub fills_in: bool,
}

const MIT: &str = "MIT License\n\nCopyright (c) {year} {name}\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software and associated documentation files (the \"Software\"), to deal\nin the Software without restriction, including without limitation the rights\nto use, copy, modify, merge, publish, distribute, sublicense, and/or sell\ncopies of the Software, and to permit persons to whom the Software is\nfurnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all\ncopies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\nIMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\nFITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\nAUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\nLIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\nOUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\nSOFTWARE.\n";

const BSD2: &str = "BSD 2-Clause License\n\nCopyright (c) {year}, {name}\n\nRedistribution and use in source and binary forms, with or without\nmodification, are permitted provided that the following conditions are met:\n\n1. Redistributions of source code must retain the above copyright notice, this\n   list of conditions and the following disclaimer.\n\n2. Redistributions in binary form must reproduce the above copyright notice,\n   this list of conditions and the following disclaimer in the documentation\n   and/or other materials provided with the distribution.\n\nTHIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS \"AS IS\"\nAND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE\nIMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE\nDISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE\nFOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL\nDAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR\nSERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER\nCAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,\nOR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE\nOF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.\n";

const BSD3: &str = "BSD 3-Clause License\n\nCopyright (c) {year}, {name}\n\nRedistribution and use in source and binary forms, with or without\nmodification, are permitted provided that the following conditions are met:\n\n1. Redistributions of source code must retain the above copyright notice, this\n   list of conditions and the following disclaimer.\n\n2. Redistributions in binary form must reproduce the above copyright notice,\n   this list of conditions and the following disclaimer in the documentation\n   and/or other materials provided with the distribution.\n\n3. Neither the name of the copyright holder nor the names of its\n   contributors may be used to endorse or promote products derived from\n   this software without specific prior written permission.\n\nTHIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS \"AS IS\"\nAND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE\nIMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE\nDISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE\nFOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL\nDAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR\nSERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER\nCAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,\nOR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE\nOF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.\n";

const ISC: &str = "ISC License\n\nCopyright (c) {year}, {name}\n\nPermission to use, copy, modify, and/or distribute this software for any\npurpose with or without fee is hereby granted, provided that the above\ncopyright notice and this permission notice appear in all copies.\n\nTHE SOFTWARE IS PROVIDED \"AS IS\" AND THE AUTHOR DISCLAIMS ALL WARRANTIES\nWITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF\nMERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR\nANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES\nWHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN\nACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF\nOR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.\n";

pub const LICENCES: &[Licence] = &[
    Licence { spdx: "MIT", name: "MIT", summary: "Very permissive: do anything, keep the notice. The usual choice for small libraries.", text: MIT, fills_in: true },
    Licence { spdx: "Apache-2.0", name: "Apache 2.0", summary: "Permissive, with an explicit patent grant. Good for larger projects and companies.", text: include_str!("../data/licences/Apache-2.0.txt"), fills_in: true },
    Licence { spdx: "GPL-3.0-or-later", name: "GNU GPL 3.0", summary: "Strong copyleft: changes and anything built on it must be shared under the GPL.", text: include_str!("../data/licences/GPL-3.0.txt"), fills_in: false },
    Licence { spdx: "LGPL-3.0-or-later", name: "GNU LGPL 3.0", summary: "Weak copyleft: the library stays free, but programs that only link to it needn't be.", text: include_str!("../data/licences/LGPL-3.0.txt"), fills_in: false },
    Licence { spdx: "AGPL-3.0-or-later", name: "GNU AGPL 3.0", summary: "The GPL, also covering use over a network: a hosted service must share its source.", text: include_str!("../data/licences/AGPL-3.0.txt"), fills_in: false },
    Licence { spdx: "MPL-2.0", name: "Mozilla Public License 2.0", summary: "File-level copyleft: changed files stay open, the rest of a program can be closed.", text: include_str!("../data/licences/MPL-2.0.txt"), fills_in: false },
    Licence { spdx: "BSD-2-Clause", name: "BSD 2-Clause", summary: "Permissive like MIT: keep the notice in source and in documentation.", text: BSD2, fills_in: true },
    Licence { spdx: "BSD-3-Clause", name: "BSD 3-Clause", summary: "BSD 2-Clause plus: don't use the author's name to promote derived products.", text: BSD3, fills_in: true },
    Licence { spdx: "ISC", name: "ISC", summary: "Like MIT in fewer words; used by much of the OpenBSD and npm world.", text: ISC, fills_in: true },
    Licence { spdx: "Unlicense", name: "The Unlicense", summary: "Gives the work to the public domain, with a fallback licence where that isn't possible.", text: include_str!("../data/licences/Unlicense.txt"), fills_in: false },
    Licence { spdx: "CC0-1.0", name: "Creative Commons Zero 1.0", summary: "Gives up all rights as far as the law allows. For data, art and code you want free of any terms.", text: include_str!("../data/licences/CC0-1.0.txt"), fills_in: false },
];

/// The licence file's text, with the year and name where it has a place for them.
pub fn licence_text(l: &Licence, year: &str, name: &str) -> String {
    let mut t = l.text.replace("{year}", year).replace("{name}", name);
    if l.spdx == "Apache-2.0" {
        t = t.replace("Copyright [yyyy] [name of copyright owner]", &format!("Copyright {year} {name}"));
    }
    t
}

/// The line to put at the top of a source file.
pub fn spdx_line(l: &Licence) -> String {
    format!("SPDX-License-Identifier: {}", l.spdx)
}

pub struct Template {
    pub name: &'static str,
    pub group: &'static str,
    pub text: &'static str,
}

const fn t(group: &'static str, name: &'static str, text: &'static str) -> Template {
    Template { name, group, text }
}

pub const TEMPLATES: &[Template] = &[
    t("Language", "Rust", "/target/\n**/*.rs.bk\n"),
    t("Language", "Python", "__pycache__/\n*.py[cod]\n*.egg-info/\n.eggs/\nbuild/\ndist/\n.venv/\nvenv/\n.pytest_cache/\n.mypy_cache/\n.ruff_cache/\n.ipynb_checkpoints/\n"),
    t("Language", "Node", "node_modules/\nnpm-debug.log*\nyarn-error.log*\n.npm/\n.yarn/cache/\n.pnpm-store/\ndist/\n.next/\n.nuxt/\ncoverage/\n*.tsbuildinfo\n"),
    t("Language", "Java", "*.class\n*.jar\n*.war\nhs_err_pid*\n.gradle/\nbuild/\ntarget/\n"),
    t("Language", "Kotlin and Android", "*.apk\n*.aab\n*.iml\n.gradle/\nbuild/\nlocal.properties\n.cxx/\n.externalNativeBuild/\ncaptures/\n"),
    t("Language", "C and C++", "*.o\n*.obj\n*.a\n*.lib\n*.so\n*.so.*\n*.dylib\n*.dll\n*.exe\n*.out\n*.d\nbuild/\ncmake-build-*/\nCMakeCache.txt\nCMakeFiles/\n"),
    t("Language", "C#  and .NET", "bin/\nobj/\n*.user\n*.suo\n.vs/\n*.nupkg\nTestResults/\n"),
    t("Language", "Go", "*.exe\n*.test\n*.out\nvendor/\n/bin/\ngo.work.sum\n"),
    t("Language", "Ruby", "*.gem\n.bundle/\nvendor/bundle/\nlog/\ntmp/\ncoverage/\n.byebug_history\n"),
    t("Language", "PHP", "vendor/\n.phpunit.result.cache\n*.log\n.env\n"),
    t("Language", "Swift", ".build/\nDerivedData/\n*.xcodeproj/xcuserdata/\n*.xcworkspace/xcuserdata/\n.swiftpm/\nPods/\n"),
    t("Language", "Dart and Flutter", ".dart_tool/\n.packages\nbuild/\n.flutter-plugins\n.flutter-plugins-dependencies\n.pub-cache/\n"),
    t("Language", "Haskell", "dist/\ndist-newstyle/\n.stack-work/\n*.hi\n*.o\n"),
    t("Language", "Elixir", "_build/\ndeps/\n*.ez\n.elixir_ls/\n"),
    t("Language", "Lua", "*.luac\nluac.out\n*.rock\n"),
    t("Language", "TeX and LaTeX", "*.aux\n*.log\n*.out\n*.toc\n*.synctex.gz\n*.fdb_latexmk\n*.fls\n*.bbl\n*.blg\n*.lof\n*.lot\n"),
    t("Language", "Zig", "zig-cache/\n.zig-cache/\nzig-out/\n"),
    t("Language", "Retro assembly", "*.o\n*.lst\n*.map\n*.sym\n*.bak\nbuild/\nout/\n"),
    t("Tool", "Visual Studio Code", ".vscode/*\n!.vscode/settings.json\n!.vscode/tasks.json\n!.vscode/launch.json\n!.vscode/extensions.json\n*.code-workspace\n"),
    t("Tool", "JetBrains IDEs", ".idea/\n*.iml\n*.iws\ncmake-build-*/\n"),
    t("Tool", "Vim and Emacs", "*.swp\n*.swo\n*~\n\\#*\\#\n.#*\n.netrwhist\n"),
    t("Tool", "Xcode", "xcuserdata/\n*.xcuserstate\nDerivedData/\n"),
    t("Tool", "Docker", ".docker/\ndocker-compose.override.yml\n"),
    t("Tool", "Terraform", ".terraform/\n*.tfstate\n*.tfstate.*\ncrash.log\n*.tfvars\n.terraform.lock.hcl\n"),
    t("Tool", "dotenv and secrets", ".env\n.env.*\n!.env.example\n*.pem\n*.key\n"),
    t("Tool", "Limoniter", "*.bak\n*.tmp\n.limoniter/\n"),
    t("System", "Windows", "Thumbs.db\nehthumbs.db\nDesktop.ini\n$RECYCLE.BIN/\n*.lnk\n"),
    t("System", "macOS", ".DS_Store\n.AppleDouble\n.LSOverride\n._*\n.Spotlight-V100\n.Trashes\n"),
    t("System", "Linux", "*~\n.directory\n.Trash-*\n.nfs*\n"),
    t("System", "Logs and temporary files", "*.log\n*.tmp\n*.temp\n*.bak\n*.orig\n*.rej\n"),
];

/// The .gitignore text for the chosen templates: each under a heading, repeated lines left out.
pub fn gitignore_text(chosen: &[usize]) -> String {
    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    for &i in chosen {
        let Some(tpl) = TEMPLATES.get(i) else { continue };
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("# {}\n", tpl.name));
        for line in tpl.text.lines() {
            // A line already given under an earlier heading isn't said again; blank and comment lines always are.
            if line.is_empty() || line.starts_with('#') && !line.starts_with("\\#") || seen.insert(line) {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Templates that suit the folder, by the files it holds (the choices to start from).
pub fn suggest(folder: &std::path::Path) -> Vec<usize> {
    let has = |n: &str| folder.join(n).exists();
    let mut want: Vec<&str> = Vec::new();
    let table: [(&[&str], &str); 11] = [
        (&["Cargo.toml"], "Rust"),
        (&["package.json"], "Node"),
        (&["pyproject.toml", "setup.py", "requirements.txt"], "Python"),
        (&["pom.xml", "build.gradle", "build.gradle.kts"], "Java"),
        (&["go.mod"], "Go"),
        (&["Gemfile"], "Ruby"),
        (&["composer.json"], "PHP"),
        (&["CMakeLists.txt", "Makefile"], "C and C++"),
        (&["Package.swift"], "Swift"),
        (&["pubspec.yaml"], "Dart and Flutter"),
        (&["Dockerfile"], "Docker"),
    ];
    for (files, name) in table {
        if files.iter().any(|f| has(f)) {
            want.push(name);
        }
    }
    if has(".vscode") {
        want.push("Visual Studio Code");
    }
    if has(".idea") {
        want.push("JetBrains IDEs");
    }
    want.extend(["Windows", "macOS", "Linux"]);
    want.iter().filter_map(|w| TEMPLATES.iter().position(|t| t.name == *w)).collect()
}

/// Adds the text to an existing .gitignore's text without repeating what it already has.
pub fn merge_into(existing: &str, add: &str) -> String {
    let have: std::collections::HashSet<&str> = existing.lines().collect();
    let mut out = existing.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for line in add.lines() {
        if line.starts_with('#') || line.is_empty() || !have.contains(line) {
            if line.is_empty() && out.ends_with("\n\n") {
                continue;
            }
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licences_are_whole_and_fill_in_the_year_and_name() {
        assert_eq!(LICENCES.len(), 11);
        for l in LICENCES {
            assert!(licence_text(l, "2026", "Ada").len() > 500, "{}", l.spdx);
            assert!(!l.summary.is_empty() && !l.name.is_empty());
        }
        let mit = licence_text(&LICENCES[0], "2026", "Ada Lovelace");
        assert!(mit.contains("Copyright (c) 2026 Ada Lovelace") && !mit.contains('{'));
        let apache = licence_text(&LICENCES[1], "2026", "Ada");
        assert!(apache.contains("Copyright 2026 Ada") && apache.contains("Apache License"));
        let by_spdx = |id: &str| LICENCES.iter().find(|l| l.spdx.starts_with(id)).unwrap();
        assert!(licence_text(by_spdx("GPL-3"), "", "").contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(licence_text(by_spdx("AGPL"), "", "").contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
        assert!(licence_text(by_spdx("LGPL"), "", "").contains("LESSER"));
        assert!(licence_text(by_spdx("MPL"), "", "").contains("Mozilla Public License"));
        assert!(licence_text(by_spdx("CC0"), "", "").contains("CC0 1.0 Universal"));
        assert!(licence_text(by_spdx("Unlicense"), "", "").contains("public domain"));
        assert_eq!(spdx_line(&LICENCES[0]), "SPDX-License-Identifier: MIT");
    }

    #[test]
    fn gitignores_combine_without_repeating() {
        let pos = |n: &str| TEMPLATES.iter().position(|t| t.name == n).unwrap();
        let text = gitignore_text(&[pos("Rust"), pos("macOS"), pos("Logs and temporary files"), pos("Linux")]);
        assert!(text.starts_with("# Rust\n/target/\n") && text.contains("# macOS\n.DS_Store"));
        assert_eq!(text.lines().filter(|l| *l == "*~").count(), 1);
        assert_eq!(gitignore_text(&[]), "");
        let merged = merge_into("/target/\n*.log", "# Rust\n/target/\n*.rs.bk\n");
        assert_eq!(merged, "/target/\n*.log\n# Rust\n*.rs.bk\n");
    }

    #[test]
    fn the_folder_suggests_its_own_kind() {
        let dir = std::env::temp_dir().join(format!("limoniter-ignore-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        let names: Vec<&str> = suggest(&dir).iter().map(|&i| TEMPLATES[i].name).collect();
        assert_eq!(names, ["Rust", "Windows", "macOS", "Linux"]);
        std::fs::remove_dir_all(&dir).ok();
    }
}
