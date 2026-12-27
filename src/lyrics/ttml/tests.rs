use super::*;
use crate::lyrics::TimedSpan;

fn lyric(body: &str) -> LyricsDocument {
    parse(&format!("<tt><body>{body}</body></tt>")).unwrap()
}

#[test]
fn manual_example_highlights_the_second_span_at_950_ms() {
    let doc = LyricsDocument::parse(include_bytes!("../../../docs/examples/cues.ttml")).unwrap();
    let line = &doc.lines[doc.at(500).unwrap()];
    assert_eq!(line.spans[1].start, 950);
    assert_eq!(line.translation, "The camera turns right.");
    assert_eq!(doc.at(3072), None);
}

#[test]
fn apple_word_clocks_are_absolute_even_in_a_timed_verse() {
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>
    <tt xmlns="http://www.w3.org/ns/ttml"
        xmlns:itunes="http://music.apple.com/lyric-ttml-internal"
        xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word">
      <head><metadata><ttm:agent xml:id="v1"><ttm:name>ignore me</ttm:name></ttm:agent>
        <iTunesMetadata><translations><translation xml:lang="en">
          <text for="L1"><span>Turn</span> left &amp; listen</text>
        </translation></translations></iTunesMetadata>
      </metadata></head>
      <body dur="04:24"><div begin="00:40" end="00:57.750">
        <p begin="00:00:44.000" end="00:00:46.000" itunes:key="L1" ttm:agent="v1">
          <span begin="00:00:44.200" end="00:00:44.800">向&#x5de6;</span>
          <span begin="00:45" end="00:45.450"><span>听</span>🎧</span>
        </p>
        <p begin="00:47" end="00:49">回正<span ttm:role="x-translation">Reset</span></p>
      </div></body>
    </tt>"#;
    let d = LyricsDocument::parse(text.as_bytes()).unwrap();
    assert_eq!(d.lines.len(), 2);
    assert!(d.has_translations && d.timed);
    let line = &d.lines[0];
    assert_eq!((line.start, line.end), (44000, Some(46000)));
    assert_eq!(line.text, "向左听🎧");
    assert_eq!(line.translation, "Turn left & listen");
    assert_eq!(
        line.spans,
        [
            TimedSpan {
                chars: 0..2,
                start: 44200,
                end: 44800
            },
            TimedSpan {
                chars: 2..4,
                start: 45000,
                end: 45450
            },
        ]
    );
    assert_eq!(d.lines[1].translation, "Reset");
    assert_eq!(d.at(43999), None);
    assert_eq!(d.at(44000), Some(0));
    assert_eq!(d.at(46000), None);
    assert_eq!(d.at(d.clock(46950, 50)), Some(1));
}

#[test]
fn standard_offsets_frames_ticks_and_duration_follow_the_enclosing_interval() {
    let text = r#"<t:tt xmlns:t="http://www.w3.org/ns/ttml" xmlns:pr="http://www.w3.org/ns/ttml#parameter"
        pr:frameRate="25" pr:tickRate="200" pr:subFrameRate="4">
      <t:body begin="1h"><t:div begin="2m" dur="9s">
        <t:p begin="00:00:01.5" end="6s" dur="2s"><t:span begin="10t" dur="5f">A</t:span> <t:span begin="00:00:00:12.2" dur="500ms">B</t:span></t:p>
        <t:p begin="8s" dur="3s">C</t:p>
        <t:p begin="10s" dur="1s">outside</t:p>
      </t:div></t:body></t:tt>"#;
    let d = LyricsDocument::parse(text.as_bytes()).unwrap();
    assert_eq!(d.lines.len(), 2);
    let line = &d.lines[0];
    assert_eq!(line.text, "A B");
    assert_eq!((line.start, line.end), (3_721_500, Some(3_723_500)));
    assert_eq!(
        line.spans,
        [
            TimedSpan {
                chars: 0..1,
                start: 3_721_550,
                end: 3_721_750
            },
            TimedSpan {
                chars: 2..3,
                start: 3_722_000,
                end: 3_722_500
            },
        ]
    );
    assert_eq!(d.lines[1].end, Some(3_729_000));
}

#[test]
fn sequential_cues_accumulate_fractional_frames_without_per_word_rounding() {
    let doc = format!(
        r#"<tt frameRate="30" frameRateMultiplier="1000 1001"><body><div timeContainer="seq">
        <p timeContainer="seq">{}</p><p begin="100ms" dur="30t">reset</p>
        </div></body></tt>"#,
        r#"<span dur="1f">a</span>"#.repeat(30)
    );
    let d = parse(&doc).unwrap();
    assert_eq!(d.lines[0].end, Some(1001));
    assert_eq!(d.lines[0].spans.len(), 30);
    assert_eq!(d.lines[0].spans[29].start, 968);
    assert_eq!((d.lines[1].start, d.lines[1].end), (1101, Some(2102)));
}

#[test]
fn word_only_lyrics_derive_line_bounds_and_keep_rests_and_untimed_text() {
    let d = lyric(
        r#"<p><span begin="1s" end="1.3s">go</span> <span begin="1.5s" end="2s">in</span>!</p>
       <p begin="3s" dur="2s"><span begin="250ms">one</span> <span begin="1s">two</span></p>"#,
    );
    assert_eq!((d.lines[0].start, d.lines[0].end), (1000, Some(2000)));
    assert_eq!(d.lines[0].text, "go in!");
    assert_eq!(d.at(2550), None);
    assert_eq!(d.lines[1].spans[0].end, 4000);
    assert_eq!(d.lines[1].spans[1].end, 5000);
}

#[test]
fn an_open_last_word_uses_the_next_line_and_an_overlapping_one_keeps_its_highlight() {
    let d = lyric(
        r#"<p begin="5.500"><span begin="5.60" end="6.0">一</span><span begin="6.2">二</span></p>
    <p begin="7.0" end="9"><span begin="7" end="7.5">三</span><span begin="8" end="9">四</span></p>
    <p begin="8.8" end="12">五</p>"#,
    );
    assert_eq!(
        d.lines[0].spans[1],
        TimedSpan {
            chars: 1..2,
            start: 6200,
            end: 7000
        }
    );
    assert_eq!(d.lines[1].end, Some(8800));
    assert_eq!(
        d.lines[1].spans[1],
        TimedSpan {
            chars: 1..2,
            start: 8000,
            end: 8800
        }
    );
    assert_eq!(d.at(8800), Some(2));
}

#[test]
fn unmarked_song_clocks_do_not_double_offset_or_split_equal_syllables() {
    let d = lyric(
        r#"<p begin="00:00:01" end="00:00:03">
        <span begin="00:00:01" end="00:00:01.9">He</span><span begin="00:00:01" end="00:00:01.9">llo</span>
        <span begin="00:00:02" end="00:00:03">there</span>
      </p>
      <p begin="00:00:10" end="00:00:12">
        <span begin="00:00:00.6" end="00:00:01">甲</span>
        <span begin="00:00:01" end="00:00:02">乙</span>
      </p>"#,
    );
    assert_eq!(d.lines[0].text, "Hello there");
    assert_eq!(
        d.lines[0].spans[0],
        TimedSpan {
            chars: 0..5,
            start: 1000,
            end: 1900
        }
    );
    assert_eq!(
        d.lines[0].spans[1],
        TimedSpan {
            chars: 6..11,
            start: 2000,
            end: 3000
        }
    );
    assert_eq!(d.lines[1].text, "甲乙");
    assert_eq!(d.lines[1].spans[0].start, 10600);
}

#[test]
fn secondary_roles_and_equal_starts_do_not_duplicate_primary_word_ranges() {
    let d = lyric(
        r#"<p begin="00:01" end="00:02" role="x-translation">译文</p>
        <p begin="00:01" end="00:02"><span begin="00:01.1" end="00:01.7">原文</span></p>
        <p begin="00:03" dur="1s">Next<span role="x-bg"><span>echo</span></span><span role="x-roman">roman</span></p>"#,
    );
    assert_eq!(d.lines.len(), 2);
    assert_eq!(d.lines[0].text, "原文");
    assert_eq!(d.lines[0].translation, "译文");
    assert_eq!(d.lines[0].spans[0].chars, 0..2);
    assert_eq!(d.lines[1].text, "Next");
    assert_eq!(d.lines[1].translation, "echo roman");
}

#[test]
fn static_ttml_and_bom_text_stay_readable_without_xml_markup() {
    let text = r#"<!-- test --><tt><head><metadata>not lyrics</metadata></head><body>
        <p>  one &amp; two<br/>three <![CDATA[<four>]]> </p>
        <p xml:space="preserve"> A   B </p></body></tt>"#;
    let bytes: Vec<_> = [0xff, 0xfe]
        .into_iter()
        .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let d = LyricsDocument::parse(&bytes).unwrap();
    assert!(!d.timed);
    assert_eq!(d.lines.len(), 2);
    assert_eq!(d.lines[0].text, "one & two three <four>");
    assert_eq!(d.lines[1].text, " A   B ");
    assert_eq!(d.at(0), None);
}

#[test]
fn malformed_documents_are_never_shown_as_plain_xml_or_expanded_as_entities() {
    for text in [
        "<tt><body><p>unclosed",
        "<tt><head><metadata>x</metadata></head></tt>",
        "<tt><body><p> </p></body></tt>",
        r#"<tt><body><p begin="00:61">bad</p></body></tt>"#,
        r#"<tt><body><p begin="NaNs">bad</p></body></tt>"#,
        r#"<tt><body><p begin="2s" end="1s">bad</p></body></tt>"#,
        r#"<tt frameRate="0"><body><p begin="5f">bad</p></body></tt>"#,
        r#"<tt><body><p begin="00:00:01:30">bad</p></body></tt>"#,
        r#"<!DOCTYPE tt [<!ENTITY intro "unsafe">]><tt><body><p>&intro;</p></body></tt>"#,
    ] {
        assert!(LyricsDocument::parse(text.as_bytes()).is_none(), "{text}");
    }
    let deep = format!(
        "<tt><body><p>{}limit{}</p></body></tt>",
        "<span>".repeat(80),
        "</span>".repeat(80)
    );
    assert!(parse(&deep).is_err());
    let long = format!(
        "<tt><body><p>{}</p></body></tt>",
        "x".repeat(MAX_LINE_BYTES + 1)
    );
    assert!(parse(&long).is_err());
    assert!(LyricsDocument::read(b"plain", true).is_err());
    assert!(
        LyricsDocument::parse(b"<00:01>still an LRC line")
            .unwrap()
            .timed
    );
}
