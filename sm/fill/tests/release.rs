//! jayos-bitwarden-fill as packaged, built in the release profile: what a test
//! has in the place of a browser, and of the public suffix list, is not taken
//! for either. The other tests here run over both, in a debug build.
#![cfg(not(debug_assertions))]

mod made;

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::Path;

use jayos_bitwarden_suggest::suffix::LIST;
use made::Made;
use serde_json::json;

#[test]
fn what_a_test_puts_in_place_of_something_is_not_heeded() {
    let mut made = Made::new();
    made.tell(&json!({ "browsers": ["firefox", "zen"], "quiet": false }));
    if !Path::new(LIST).exists() {
        // The list the test made is there, and is not read.
        assert_eq!(made.end(), Some(1));
        assert!(made.file("stderr").contains("public suffix list"), "{}", made.file("stderr"));
        return;
    }
    made.wait_for(|said| said["listening"] == true);
    let mut stream = UnixStream::connect(&made.socket).unwrap();
    let mut said = Vec::new();
    let _ = stream.read_to_end(&mut said);
    assert!(said.is_empty(), "the test's own program was let in");
}
