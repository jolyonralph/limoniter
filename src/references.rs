//! Two look-up tables for coders: HTTP status codes and MIME types. The codes and types are facts (IANA's
//! registries); what each is for is written here in Limoniter's own words. The window is `assets_host`.

/// One HTTP status code.
pub struct Status {
    pub code: u16,
    pub name: &'static str,
    /// What it means and when a server sends it.
    pub text: &'static str,
    /// Registered with IANA (false for the common unofficial ones).
    pub registered: bool,
}

const fn s(code: u16, name: &'static str, text: &'static str) -> Status {
    Status { code, name, text, registered: true }
}

const fn u(code: u16, name: &'static str, text: &'static str) -> Status {
    Status { code, name, text, registered: false }
}

pub const STATUS: &[Status] = &[
    s(100, "Continue", "The start of the request was fine, so the client can go on and send the body. Used with Expect: 100-continue to avoid sending a big body that would be refused."),
    s(101, "Switching Protocols", "The server agrees to change protocol as the Upgrade header asked, most often to WebSocket."),
    s(102, "Processing", "WebDAV: the server has the request and is still working on it, so the client shouldn't time out. Rarely seen now."),
    s(103, "Early Hints", "A first answer sent before the real one, with Link headers so the browser can start loading styles and scripts early."),
    s(200, "OK", "The request worked, and the response carries the result. The normal answer to GET, and to POST that returns what it made."),
    s(201, "Created", "Something was made. Send it after a POST or PUT that creates a thing, with a Location header giving where it now lives."),
    s(202, "Accepted", "The request was taken and will be dealt with later. Use it for queued or background work; say where to look for the outcome."),
    s(203, "Non-Authoritative Information", "Success, but a proxy changed what the origin server sent. Seldom used."),
    s(204, "No Content", "Success with nothing to send back. Good for a DELETE or a save that has no result to show."),
    s(205, "Reset Content", "Success; the client should clear the form or view the request came from."),
    s(206, "Partial Content", "Only the part asked for by a Range header is sent: resuming downloads, seeking in video."),
    s(207, "Multi-Status", "WebDAV: one response holding a separate status for each of several things."),
    s(208, "Already Reported", "WebDAV: the members of a binding were already listed earlier in this response, so they aren't repeated."),
    s(226, "IM Used", "The response is the result of applying one or more instance manipulations (delta encoding) to the resource. Rare."),
    s(300, "Multiple Choices", "There are several versions of the thing and the client may pick one. Rarely used because there's no standard way to choose."),
    s(301, "Moved Permanently", "The address has changed for good. Browsers and search engines update their links. Clients may turn a POST into a GET."),
    s(302, "Found", "A temporary move: ask at the Location given, but keep using this address. Clients may turn a POST into a GET."),
    s(303, "See Other", "The result is elsewhere, and should be fetched with GET. Send it after a POST so a refresh doesn't repeat the action."),
    s(304, "Not Modified", "What the client already has is still current (it sent If-None-Match or If-Modified-Since), so no body is sent."),
    s(305, "Use Proxy", "Deprecated: go through a proxy named by Location. Browsers ignore it for security reasons."),
    s(306, "(Unused)", "Once 'Switch Proxy'. Reserved and no longer used."),
    s(307, "Temporary Redirect", "Like 302, but the method and body must stay the same: a POST is repeated as a POST."),
    s(308, "Permanent Redirect", "Like 301, but the method and body must stay the same. Use it to move an API endpoint for good."),
    s(400, "Bad Request", "The request can't be understood: broken syntax, a bad header, a body that isn't valid. The client should fix it, not retry."),
    s(401, "Unauthorized", "No valid credentials (despite the name, it means unauthenticated). Send a WWW-Authenticate header saying how to log in."),
    s(402, "Payment Required", "Reserved for payment schemes. A few services use it when a plan or credit has run out."),
    s(403, "Forbidden", "The server knows who you are (or doesn't care) and refuses anyway. Permissions, not login, are the problem."),
    s(404, "Not Found", "Nothing is at this address, or the server won't say it is there. The most familiar error."),
    s(405, "Method Not Allowed", "The address exists but not for this method (say POST to a read-only page). Send an Allow header listing what works."),
    s(406, "Not Acceptable", "The server can't make a response matching the client's Accept headers (type, language, encoding)."),
    s(407, "Proxy Authentication Required", "Like 401, but the proxy in between wants credentials."),
    s(408, "Request Timeout", "The server gave up waiting for the client to finish sending the request. The client may try again."),
    s(409, "Conflict", "The request clashes with the state of the thing: an edit based on an old version, a name already taken."),
    s(410, "Gone", "It was here and was removed on purpose, for good. Stronger than 404; search engines drop it sooner."),
    s(411, "Length Required", "The server insists on a Content-Length header."),
    s(412, "Precondition Failed", "A condition in the headers (If-Match, If-Unmodified-Since) wasn't true. Used to stop lost updates."),
    s(413, "Content Too Large", "The body is bigger than the server will take. (Once 'Payload Too Large' and 'Request Entity Too Large'.)"),
    s(414, "URI Too Long", "The address is longer than the server will handle, often a form sent by GET that should be a POST."),
    s(415, "Unsupported Media Type", "The body is in a format the server doesn't accept at this address. Check Content-Type."),
    s(416, "Range Not Satisfiable", "The Range asked for lies outside the thing. Send Content-Range with its real size."),
    s(417, "Expectation Failed", "The server can't meet what the Expect header asked for."),
    s(418, "(Unused)", "IANA lists it unused. It is best known as 'I'm a teapot', the 1998 April Fools' joke (RFC 2324), which some servers answer for fun."),
    s(421, "Misdirected Request", "The request went to a server that can't answer for that host name, as can happen when HTTP/2 connections are reused."),
    s(422, "Unprocessable Content", "The syntax is right but the content isn't acceptable: a form that fails validation. Common in APIs."),
    s(423, "Locked", "WebDAV: the thing is locked."),
    s(424, "Failed Dependency", "WebDAV: this failed because something it depended on failed."),
    s(425, "Too Early", "The server won't risk handling a request that could be replayed (TLS early data)."),
    s(426, "Upgrade Required", "The client must switch to another protocol, named in the Upgrade header, to go on."),
    s(428, "Precondition Required", "The server wants the request to be conditional (If-Match) so that edits can't overwrite each other unseen."),
    s(429, "Too Many Requests", "Rate limiting: the client sent too many in a while. Retry-After says how long to wait."),
    s(431, "Request Header Fields Too Large", "The headers, as a whole or one of them, are too big. Often too many cookies."),
    s(451, "Unavailable For Legal Reasons", "Withheld because of a legal demand (a court order, a block). Named for Fahrenheit 451."),
    s(500, "Internal Server Error", "The server hit a problem it can't name. The catch-all for a bug or crash; the client can't fix it."),
    s(501, "Not Implemented", "The server doesn't support the method or the feature needed to do this."),
    s(502, "Bad Gateway", "A server acting as a gateway or proxy got a bad answer from the one behind it."),
    s(503, "Service Unavailable", "Not able to take requests now: overloaded or down for maintenance. Add Retry-After if the time is known."),
    s(504, "Gateway Timeout", "A gateway or proxy waited too long for the server behind it."),
    s(505, "HTTP Version Not Supported", "The server won't speak the HTTP version the request used."),
    s(506, "Variant Also Negotiates", "A setup mistake: the chosen variant is itself set up to negotiate, so negotiation loops."),
    s(507, "Insufficient Storage", "WebDAV: no room on the server to store what's needed to finish the request."),
    s(508, "Loop Detected", "WebDAV: the server found an endless loop while handling the request."),
    s(510, "Not Extended", "Obsolete: the request needs further extensions the client didn't declare."),
    s(511, "Network Authentication Required", "The client must log in to the network first, as at a hotel's or café's Wi-Fi portal."),
    u(444, "No Response (nginx)", "nginx: the connection is closed with nothing sent. Used to drop unwanted requests."),
    u(499, "Client Closed Request (nginx)", "nginx: the client hung up before the server finished answering."),
    u(520, "Web Server Returned an Unknown Error (Cloudflare)", "Cloudflare: the server behind it gave an answer Cloudflare couldn't make sense of."),
    u(521, "Web Server Is Down (Cloudflare)", "Cloudflare: the server behind it refused the connection."),
    u(522, "Connection Timed Out (Cloudflare)", "Cloudflare: couldn't connect to the server behind it in time."),
    u(523, "Origin Is Unreachable (Cloudflare)", "Cloudflare: no route to the server behind it."),
    u(524, "A Timeout Occurred (Cloudflare)", "Cloudflare: connected, but the server behind it was too slow to answer."),
];

/// Which family a code is in.
pub fn class_of(code: u16) -> &'static str {
    match code / 100 {
        1 => "Informational",
        2 => "Success",
        3 => "Redirection",
        4 => "Client error",
        5 => "Server error",
        _ => "",
    }
}

/// Codes matching what's typed: a number (or its start, or "4xx"), or words from the name or the text.
pub fn find_status(query: &str) -> Vec<&'static Status> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return STATUS.iter().collect();
    }
    let digits: String = q.chars().take_while(char::is_ascii_digit).collect();
    let by_number = !digits.is_empty() && (q.len() == digits.len() || q[digits.len()..].chars().all(|c| c == 'x'));
    STATUS
        .iter()
        .filter(|st| {
            if by_number {
                st.code.to_string().starts_with(&digits)
            } else {
                q.split_whitespace().all(|w| st.name.to_lowercase().contains(w) || st.text.to_lowercase().contains(w) || class_of(st.code).to_lowercase().contains(w))
            }
        })
        .collect()
}

/// The line to put in a file: `404 Not Found`.
pub fn status_line(st: &Status) -> String {
    format!("{} {}", st.code, st.name)
}

/// One MIME type and the extensions it goes with (the first is the usual one).
pub struct Mime {
    pub kind: &'static str,
    pub extensions: &'static [&'static str],
    pub note: &'static str,
}

const fn m(kind: &'static str, extensions: &'static [&'static str], note: &'static str) -> Mime {
    Mime { kind, extensions, note }
}

pub const MIME: &[Mime] = &[
    m("text/plain", &["txt", "text", "log", "conf", "ini"], "Plain text"),
    m("text/html", &["html", "htm"], "Web page"),
    m("text/css", &["css"], "Style sheet"),
    m("text/csv", &["csv"], "Comma-separated values"),
    m("text/tab-separated-values", &["tsv"], "Tab-separated values"),
    m("text/markdown", &["md", "markdown"], "Markdown"),
    m("text/javascript", &["js", "mjs"], "JavaScript"),
    m("text/calendar", &["ics"], "iCalendar"),
    m("text/vcard", &["vcf"], "vCard contact"),
    m("text/xml", &["xml"], "XML read as text"),
    m("text/x-python", &["py"], "Python source (not registered, widely used)"),
    m("text/x-c", &["c", "h"], "C source (not registered, widely used)"),
    m("text/x-rust", &["rs"], "Rust source (not registered, widely used)"),
    m("text/yaml", &["yaml", "yml"], "YAML"),
    m("application/json", &["json", "map"], "JSON"),
    m("application/ld+json", &["jsonld"], "JSON-LD"),
    m("application/geo+json", &["geojson"], "GeoJSON"),
    m("application/xml", &["xml", "xsl", "xsd"], "XML"),
    m("application/xhtml+xml", &["xhtml"], "XHTML"),
    m("application/atom+xml", &["atom"], "Atom feed"),
    m("application/rss+xml", &["rss"], "RSS feed"),
    m("application/javascript", &["js"], "JavaScript (the old type; text/javascript is current)"),
    m("application/wasm", &["wasm"], "WebAssembly"),
    m("application/manifest+json", &["webmanifest"], "Web app manifest"),
    m("application/toml", &["toml"], "TOML"),
    m("application/sql", &["sql"], "SQL"),
    m("application/graphql", &["graphql", "gql"], "GraphQL"),
    m("application/pdf", &["pdf"], "PDF"),
    m("application/postscript", &["ps", "eps", "ai"], "PostScript"),
    m("application/rtf", &["rtf"], "Rich Text Format"),
    m("application/msword", &["doc"], "Word (old)"),
    m("application/vnd.openxmlformats-officedocument.wordprocessingml.document", &["docx"], "Word"),
    m("application/vnd.ms-excel", &["xls"], "Excel (old)"),
    m("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", &["xlsx"], "Excel"),
    m("application/vnd.ms-powerpoint", &["ppt"], "PowerPoint (old)"),
    m("application/vnd.openxmlformats-officedocument.presentationml.presentation", &["pptx"], "PowerPoint"),
    m("application/vnd.oasis.opendocument.text", &["odt"], "OpenDocument text"),
    m("application/vnd.oasis.opendocument.spreadsheet", &["ods"], "OpenDocument spreadsheet"),
    m("application/vnd.oasis.opendocument.presentation", &["odp"], "OpenDocument presentation"),
    m("application/epub+zip", &["epub"], "EPUB book"),
    m("application/zip", &["zip"], "ZIP archive"),
    m("application/gzip", &["gz", "tgz"], "gzip"),
    m("application/x-tar", &["tar"], "tar archive"),
    m("application/x-bzip2", &["bz2"], "bzip2"),
    m("application/x-xz", &["xz"], "xz"),
    m("application/zstd", &["zst"], "Zstandard"),
    m("application/x-7z-compressed", &["7z"], "7-Zip"),
    m("application/vnd.rar", &["rar"], "RAR"),
    m("application/x-lha", &["lha", "lzh"], "LHA (Amiga and DOS)"),
    m("application/x-amiga-disk-format", &["adf"], "Amiga disk image (not registered)"),
    m("application/java-archive", &["jar"], "Java archive"),
    m("application/vnd.android.package-archive", &["apk"], "Android package"),
    m("application/x-msdownload", &["exe", "dll"], "Windows program"),
    m("application/x-apple-diskimage", &["dmg"], "macOS disk image"),
    m("application/x-debian-package", &["deb"], "Debian package"),
    m("application/x-sh", &["sh"], "Shell script"),
    m("application/x-httpd-php", &["php"], "PHP"),
    m("application/x-sqlite3", &["sqlite", "sqlite3", "db"], "SQLite database"),
    m("application/octet-stream", &["bin", "dat", "o", "so"], "Any bytes; the type to use when none fits"),
    m("application/x-www-form-urlencoded", &[], "A form's fields, as name=value pairs"),
    m("multipart/form-data", &[], "A form with files, in parts"),
    m("application/x-ndjson", &["ndjson", "jsonl"], "Lines of JSON"),
    m("application/yaml", &["yaml", "yml"], "YAML (the registered type)"),
    m("application/x-ipynb+json", &["ipynb"], "Jupyter notebook (not registered)"),
    m("application/vnd.ms-fontobject", &["eot"], "Embedded OpenType font"),
    m("font/woff", &["woff"], "Web font"),
    m("font/woff2", &["woff2"], "Web font 2"),
    m("font/ttf", &["ttf"], "TrueType font"),
    m("font/otf", &["otf"], "OpenType font"),
    m("image/png", &["png"], "PNG picture"),
    m("image/jpeg", &["jpg", "jpeg", "jpe"], "JPEG picture"),
    m("image/gif", &["gif"], "GIF picture"),
    m("image/webp", &["webp"], "WebP picture"),
    m("image/avif", &["avif"], "AVIF picture"),
    m("image/svg+xml", &["svg", "svgz"], "SVG drawing"),
    m("image/bmp", &["bmp"], "Windows bitmap"),
    m("image/x-icon", &["ico"], "Icon (also image/vnd.microsoft.icon)"),
    m("image/tiff", &["tif", "tiff"], "TIFF picture"),
    m("image/heic", &["heic"], "HEIC picture"),
    m("image/vnd.adobe.photoshop", &["psd"], "Photoshop"),
    m("image/x-iff", &["iff", "ilbm"], "Amiga IFF picture (not registered)"),
    m("image/x-pcx", &["pcx"], "PCX picture (not registered)"),
    m("audio/mpeg", &["mp3"], "MP3"),
    m("audio/wav", &["wav"], "WAV (also audio/x-wav, audio/wave)"),
    m("audio/ogg", &["oga", "ogg", "opus"], "Ogg audio"),
    m("audio/flac", &["flac"], "FLAC"),
    m("audio/aac", &["aac"], "AAC"),
    m("audio/mp4", &["m4a"], "MPEG-4 audio"),
    m("audio/aiff", &["aif", "aiff"], "AIFF (also audio/x-aiff)"),
    m("audio/midi", &["mid", "midi"], "MIDI"),
    m("audio/webm", &["weba"], "WebM audio"),
    m("audio/x-mod", &["mod", "xm", "s3m", "it", "med"], "Tracker module (not registered)"),
    m("video/mp4", &["mp4", "m4v"], "MPEG-4 video"),
    m("video/webm", &["webm"], "WebM video"),
    m("video/ogg", &["ogv"], "Ogg video"),
    m("video/quicktime", &["mov"], "QuickTime"),
    m("video/x-msvideo", &["avi"], "AVI"),
    m("video/x-matroska", &["mkv"], "Matroska"),
    m("video/mpeg", &["mpg", "mpeg"], "MPEG video"),
    m("video/mp2t", &["ts"], "MPEG transport stream (a TypeScript file shares .ts)"),
    m("text/x-typescript", &["ts", "tsx"], "TypeScript (not registered)"),
    m("model/gltf-binary", &["glb"], "glTF 3D model"),
    m("model/gltf+json", &["gltf"], "glTF 3D model, as JSON"),
    m("model/obj", &["obj"], "Wavefront OBJ"),
    m("model/stl", &["stl"], "STL"),
    m("application/x-shockwave-flash", &["swf"], "Flash (dead)"),
    m("application/vnd.ms-cab-compressed", &["cab"], "Windows cabinet"),
    m("application/x-iso9660-image", &["iso"], "Disc image"),
    m("application/vnd.google-earth.kml+xml", &["kml"], "Google Earth KML"),
    m("application/gpx+xml", &["gpx"], "GPS track"),
    m("application/x-bittorrent", &["torrent"], "BitTorrent"),
    m("application/pgp-signature", &["sig", "asc"], "PGP signature"),
    m("application/x-x509-ca-cert", &["crt", "pem", "der"], "Certificate"),
    m("application/x-pkcs12", &["p12", "pfx"], "PKCS#12 keys"),
    m("application/vnd.apple.mpegurl", &["m3u8"], "HLS playlist"),
    m("audio/x-mpegurl", &["m3u"], "Playlist"),
    m("application/x-latex", &["tex", "latex"], "LaTeX"),
    m("application/x-ruby", &["rb"], "Ruby (not registered)"),
    m("text/x-java-source", &["java"], "Java source (not registered)"),
    m("text/x-go", &["go"], "Go source (not registered)"),
    m("text/x-asm", &["s", "asm"], "Assembly source"),
    m("text/x-diff", &["diff", "patch"], "Patch"),
];

/// One lookup result: the type, with the extension that matched, if any.
pub fn find_mime(query: &str) -> Vec<&'static Mime> {
    let q = query.trim().trim_start_matches('.').to_lowercase();
    if q.is_empty() {
        return MIME.iter().collect();
    }
    let exact: Vec<&Mime> = MIME.iter().filter(|t| t.extensions.contains(&q.as_str())).collect();
    let mut found = exact.clone();
    for t in MIME {
        if !exact.iter().any(|e| std::ptr::eq(*e, t)) && (t.kind.contains(&q) || t.note.to_lowercase().contains(&q) || t.extensions.iter().any(|e| e.starts_with(&q))) {
            found.push(t);
        }
    }
    found
}

/// The usual type for a file's name, from its extension.
pub fn mime_for_name(name: &str) -> Option<&'static Mime> {
    let ext = std::path::Path::new(name).extension()?.to_string_lossy().to_lowercase();
    MIME.iter().find(|t| t.extensions.first() == Some(&ext.as_str())).or_else(|| MIME.iter().find(|t| t.extensions.contains(&ext.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_code_is_there_once_and_in_order() {
        let registered: Vec<u16> = STATUS.iter().filter(|s| s.registered).map(|s| s.code).collect();
        let want: Vec<u16> = [100..=103, 200..=208, 226..=226, 300..=308, 400..=418, 421..=426, 428..=429, 431..=431, 451..=451, 500..=508, 510..=511].into_iter().flatten().collect();
        assert_eq!(registered, want);
        assert!(STATUS.iter().all(|s| !s.text.is_empty() && !s.name.is_empty()));
        let mut all: Vec<u16> = STATUS.iter().map(|s| s.code).collect();
        all.dedup();
        assert_eq!(all.len(), STATUS.len());
    }

    #[test]
    fn status_search_by_number_class_and_words() {
        assert_eq!(find_status("404")[0].name, "Not Found");
        assert_eq!(find_status("4xx").iter().filter(|s| s.code < 500).count(), find_status("4").len());
        assert!(find_status("30").iter().all(|s| (300..310).contains(&s.code)));
        assert!(find_status("teapot").iter().any(|s| s.code == 418));
        assert!(find_status("rate limit").iter().any(|s| s.code == 429));
        assert!(find_status("server error").iter().any(|s| s.code == 500));
        assert!(find_status("zzzzz").is_empty());
        assert_eq!(status_line(find_status("204")[0]), "204 No Content");
    }

    #[test]
    fn mime_both_ways() {
        assert_eq!(mime_for_name("photo.JPG").unwrap().kind, "image/jpeg");
        assert_eq!(mime_for_name("dir/app.min.js").unwrap().kind, "text/javascript");
        assert_eq!(mime_for_name("a.xml").unwrap().kind, "text/xml");
        assert!(mime_for_name("README").is_none());
        assert_eq!(find_mime(".png")[0].kind, "image/png");
        assert!(find_mime("image/").len() >= 8);
        assert!(find_mime("spreadsheet").iter().any(|t| t.extensions.contains(&"xlsx")));
        let mut seen = std::collections::HashSet::new();
        assert!(MIME.iter().all(|t| seen.insert(t.kind) || t.kind.is_empty()), "a type listed twice");
    }
}
