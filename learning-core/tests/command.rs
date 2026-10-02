use learning_core::command::{Command, CommandError};

#[test]
fn quoted_utf8_escaped_and_empty_arguments() {
    let cmd = Command::parse("writefile 'note.txt' \"你好 world\" '' a\\ b \"a\\\"b\"").unwrap();
    assert_eq!(
        &cmd.args()[..cmd.len()],
        &["writefile", "note.txt", "你好 world", "", "a b", "a\"b"]
    );
}

#[test]
fn invalid_and_bounded_commands() {
    assert!(Command::parse("x a\0b").is_err());
    assert!(matches!(
        Command::parse("x 'unterminated"),
        Err(CommandError::UnclosedQuote)
    ));
    assert!(matches!(
        Command::parse("x \\"),
        Err(CommandError::TrailingEscape)
    ));
    assert!(matches!(
        Command::parse(&"x".repeat(256)),
        Err(CommandError::InputTooLong)
    ));
    assert!(matches!(
        Command::parse(&"x ".repeat(17)),
        Err(CommandError::TooManyArgs)
    ));
    assert!(Command::parse(" \t").unwrap().len() == 0);
    assert_eq!(&Command::parse("a\"b\"'c'").unwrap().args()[..1], &["abc"]);
}
