use super::*;

#[test]
fn names_check_like_file_names() {
    assert!(check_name("Two-Step Garage 132").is_ok());
    assert!(check_name("  ").is_err());
    assert!(check_name("a/b").is_err());
    assert!(check_name(".hidden").is_err());
    assert!(check_name(&"x".repeat(MAX_NAME + 1)).is_err());
}

#[test]
fn licences_guess_from_where_a_sound_lives() {
    assert_eq!(guess_licence("lib:kit/kick-808-short.flac"), Licence::Bundled);
    assert_eq!(guess_licence("/Users/me/Splice/sounds/kick.wav"), Licence::ThirdParty);
    assert_eq!(guess_licence("C:\\Packs\\Looperman\\vox.wav"), Licence::ThirdParty);
    assert_eq!(guess_licence("/Users/me/Music/take 3.wav"), Licence::Unknown);
    assert!(Licence::Own.may_travel() && Licence::Bundled.may_travel());
    assert!(!Licence::ThirdParty.may_travel() && !Licence::NoRedistribution.may_travel() && !Licence::Unknown.may_travel());
}

#[test]
fn a_style_document_round_trips_and_refuses_bad_input() {
    let s = factory::find("Two-Step Garage 132").expect("the factory Style builds");
    let text = s.to_json().unwrap();
    assert_eq!(Style::from_json(&text).unwrap(), s);
    let newer = text.replacen(&format!("\"version\": {VERSION}"), "\"version\": 99", 1);
    assert!(Style::from_json(&newer).unwrap_err().contains("newer"));
    assert!(Style::from_json("{\"format\":\"wave-fx-chain\",\"version\":1}").is_err());
    let mut bad = s.clone();
    bad.macros[0].targets[0].part = "nope".into();
    assert!(bad.check().is_err());
}

#[test]
fn roles_parse_by_id() {
    for r in Role::ALL {
        assert_eq!(Role::parse(r.id()), Some(r));
    }
    assert_eq!(Role::parse("BASS"), Some(Role::Bass));
    assert!(Role::parse("tuba").is_none());
}
