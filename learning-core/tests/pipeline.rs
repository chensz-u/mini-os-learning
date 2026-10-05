use learning_core::pipeline::{Pipeline, PipelineError};

#[test]
fn parses_compact_pipeline_and_redirections() {
    let pipeline = Pipeline::parse("cat<note.txt|upper|wc>result.txt").unwrap();
    assert_eq!(pipeline.len(), 3);
    assert_eq!(pipeline.stage(0).unwrap().command.args()[..1], ["cat"]);
    assert_eq!(pipeline.stage(0).unwrap().input(), Some("note.txt"));
    assert_eq!(pipeline.stage(1).unwrap().command.args()[..1], ["upper"]);
    assert_eq!(pipeline.stage(2).unwrap().command.args()[..1], ["wc"]);
    assert_eq!(pipeline.stage(2).unwrap().output(), Some("result.txt"));
    assert!(!pipeline.stage(2).unwrap().append());
}

#[test]
fn preserves_command_arguments_for_execv() {
    let pipeline = Pipeline::parse("writefile source.txt abcXYZ").unwrap();
    let command = &pipeline.stage(0).unwrap().command;
    assert_eq!(command.len(), 3);
    assert_eq!(
        &command.args()[..command.len()],
        ["writefile", "source.txt", "abcXYZ"]
    );
}

#[test]
fn keeps_quoted_empty_utf8_and_operator_arguments() {
    let pipeline = Pipeline::parse("echo \"a | b > c\" '' '中文' x\\|y").unwrap();
    assert_eq!(pipeline.len(), 1);
    assert_eq!(
        &pipeline.stage(0).unwrap().command.args()[..5],
        ["echo", "a | b > c", "", "中文", "x|y"]
    );
}

#[test]
fn distinguishes_truncate_and_append() {
    let truncate = Pipeline::parse("cat<in>out").unwrap();
    let append = Pipeline::parse("cat<in>>out").unwrap();
    assert_eq!(truncate.stage(0).unwrap().input(), Some("in"));
    assert_eq!(truncate.stage(0).unwrap().output(), Some("out"));
    assert!(!truncate.stage(0).unwrap().append());
    assert!(append.stage(0).unwrap().append());
}

#[test]
fn rejects_malformed_or_unsupported_shell_syntax() {
    for line in [
        "|cat",
        "cat|",
        "cat||wc",
        "cat| |wc",
        "cat<",
        "cat>",
        "cat>>",
        "cat;wc",
        "cat&&wc",
        "cat&",
        "cat 'unfinished",
        "cat trailing\\",
        "cat|cat|cat|cat|cat",
        "cat>one>two",
        "cat|wc<in",
        "cat|wc>out|cat",
    ] {
        assert!(Pipeline::parse(line).is_err(), "accepted {line:?}");
    }
}

#[test]
fn bounds_each_stage_argument_count_and_line_length() {
    let too_many = core::iter::once("echo")
        .chain(core::iter::repeat_n("x", 16))
        .collect::<std::vec::Vec<_>>()
        .join(" ");
    assert_eq!(
        Pipeline::parse(&too_many).unwrap_err(),
        PipelineError::TooManyArgs
    );
    assert_eq!(
        Pipeline::parse(&"x".repeat(256)).unwrap_err(),
        PipelineError::InputTooLong
    );
}
