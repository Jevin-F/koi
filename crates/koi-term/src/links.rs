//! Terminal hyperlinks (OSC 8) and web addresses written in the text.

use std::path::PathBuf;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use url::Url;

/// A browser destination or a local file with a normalized file URL.
#[derive(Debug, PartialEq, Eq)]
pub enum Link {
    Web(String),
    File { path: PathBuf, url: String },
}

/// Only explicit hyperlinks can name a file. Codex includes the host in
/// its file URLs, which must match this computer before we use the path.
fn hyperlink(uri: &str) -> Option<Link> {
    if is_web(uri) {
        return Some(Link::Web(uri.to_owned()));
    }
    let (host, path) = uri.strip_prefix("file://")?.split_once('/')?;
    if !host.is_empty()
        && !host.eq_ignore_ascii_case("localhost")
        && !host.eq_ignore_ascii_case(gethostname::gethostname().to_str()?)
    {
        return None;
    }
    if path.starts_with(['/', '\\']) || path.contains(char::is_control) {
        return None;
    }
    let url = Url::parse(&format!("file:///{path}")).ok()?;
    let path = url.to_file_path().ok()?;
    let text = path.to_str()?;
    if text.contains(char::is_control) || text.starts_with("//") {
        return None;
    }
    let url = Url::from_file_path(&path).ok()?.into();
    Some(Link::File { path, url })
}

/// Finds the destination under either half of a wide character.
pub fn link_at<T: EventListener>(term: &Term<T>, mut point: Point) -> Option<Link> {
    let grid = term.grid();
    if point.column.0 > 0 && grid[point].flags.contains(Flags::WIDE_CHAR_SPACER) {
        point.column -= 1;
    }
    if let Some(link) = grid[point].hyperlink() {
        return hyperlink(link.uri());
    }
    // Plain addresses end at whitespace or a non-ASCII character. Avoid
    // rebuilding a wrapped line on hover when this cell cannot be part of it.
    if !grid[point].c.is_ascii_graphic() {
        return None;
    }
    let last = Column(grid.columns() - 1);
    let wraps = |line: Line| grid[line][last].flags.contains(Flags::WRAPLINE);
    let mut line = point.line;
    while line > grid.topmost_line() && wraps(line - 1) {
        line -= 1;
    }
    // The rows of the logical line, as text, noting where `point` falls.
    let mut text = String::new();
    let mut at = None;
    loop {
        for column in 0..grid.columns() {
            let cell = &grid[line][Column(column)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            if line == point.line && column == point.column.0 {
                at = Some(text.len());
            }
            text.push(cell.c);
        }
        if line >= grid.bottommost_line() || !wraps(line) {
            break;
        }
        line += 1;
    }
    url_at(&text, at?).map(|url| Link::Web(url.to_owned()))
}

fn is_web(uri: &str) -> bool {
    uri.starts_with("http://") || uri.starts_with("https://")
}

/// The address in `text` covering byte `at`. An address ends at a space,
/// a character not allowed in addresses, or a non-ASCII character such as
/// CJK punctuation; trailing punctuation is left out.
fn url_at(text: &str, at: usize) -> Option<&str> {
    text.match_indices("http").find_map(|(start, _)| {
        let rest = &text[start..];
        if !is_web(rest) {
            return None;
        }
        let end = rest
            .find(|c: char| !c.is_ascii_graphic() || "<>\"'`{}|\\^".contains(c))
            .unwrap_or(rest.len());
        let url = trim_punctuation(&rest[..end]);
        let has_host = url
            .split_once("://")
            .is_some_and(|(_, host)| !host.is_empty());
        (has_host && (start..start + url.len()).contains(&at)).then_some(url)
    })
}

/// `url` without trailing sentence punctuation, or closing brackets that
/// do not close one opened inside it, as in `(see https://a.dev/x)`.
fn trim_punctuation(mut url: &str) -> &str {
    loop {
        let unbalanced = |open: char, close: char| {
            url.ends_with(close) && url.matches(close).count() > url.matches(open).count()
        };
        if url.ends_with(['.', ',', ';', ':', '!', '?'])
            || unbalanced('(', ')')
            || unbalanced('[', ']')
        {
            url = &url[..url.len() - 1];
        } else {
            return url;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GridSize;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    fn term(output: &str, columns: u16) -> Term<VoidListener> {
        let size = GridSize {
            columns,
            lines: 4,
            cell_width: 8,
            cell_height: 16,
        };
        let mut term = Term::new(Config::default(), &size, VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, output.as_bytes());
        term
    }

    fn at(line: i32, column: usize) -> Point {
        Point::new(Line(line), Column(column))
    }

    #[test]
    fn finds_addresses_in_text() {
        let text = "see https://koi.dev/a_(b) and (http://x.io/y).";
        let index = |part: &str| text.find(part).unwrap();
        assert_eq!(url_at(text, index("koi")), Some("https://koi.dev/a_(b)"));
        assert_eq!(url_at(text, index("x.io")), Some("http://x.io/y"));
        assert_eq!(url_at(text, index("see")), None);
        assert_eq!(
            url_at("访问 https://a.dev/x，然后", 8),
            Some("https://a.dev/x")
        );
        assert_eq!(url_at("https:// nothing", 2), None);
        assert_eq!(url_at("ftp://a.dev", 2), None);
    }

    #[test]
    fn addresses_may_wrap_across_rows() {
        let term = term("go https://koi.dev/long/path ok", 12);
        assert_eq!(
            link_at(&term, at(1, 2)),
            Some(Link::Web("https://koi.dev/long/path".into()))
        );
        assert_eq!(
            link_at(&term, at(0, 5)),
            Some(Link::Web("https://koi.dev/long/path".into()))
        );
        assert_eq!(link_at(&term, at(0, 0)), None);
    }

    #[test]
    fn program_hyperlinks_win_and_remote_files_are_ignored() {
        let term = term(
            "\x1b]8;;https://koi.dev/docs\x1b\\docs\x1b]8;;\x1b\\ \x1b]8;;file://remote.invalid/a.png\x1b\\file\x1b]8;;\x1b\\",
            40,
        );
        assert_eq!(
            link_at(&term, at(0, 1)),
            Some(Link::Web("https://koi.dev/docs".into()))
        );
        assert_eq!(link_at(&term, at(0, 6)), None);
    }

    #[test]
    fn codex_file_links_open_on_either_half_of_a_chinese_label() {
        for host in [
            "".to_owned(),
            "localhost".to_owned(),
            gethostname::gethostname().into_string().unwrap(),
        ] {
            let output =
                format!("\x1b]8;;file://{host}/repo/a%20b.png#L12\x07高清图\x1b]8;;\x07 end");
            let term = term(&output, 24);
            for column in 0..6 {
                assert_eq!(
                    link_at(&term, at(0, column)),
                    Some(Link::File {
                        path: PathBuf::from("/repo/a b.png"),
                        url: "file:///repo/a%20b.png".into(),
                    })
                );
            }
            assert_eq!(link_at(&term, at(0, 7)), None);
        }
    }

    #[test]
    fn file_links_require_an_explicit_local_destination() {
        for url in [
            "file:///repo/%00.png",
            "file:////other/path",
            "javascript:alert(1)",
            "data:,hello",
            "ssh://host/path",
        ] {
            assert_eq!(hyperlink(url), None);
        }
        assert_eq!(link_at(&term("file:///a.png", 20), at(0, 9)), None);
    }

    #[test]
    fn wide_characters_keep_columns_aligned() {
        let term = term("中文 https://a.dev", 30);
        for column in 0..5 {
            assert_eq!(link_at(&term, at(0, column)), None);
        }
        assert_eq!(
            link_at(&term, at(0, 6)),
            Some(Link::Web("https://a.dev".into()))
        );
    }
}
