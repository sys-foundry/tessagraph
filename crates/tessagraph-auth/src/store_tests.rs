use super::*;
use std::sync::atomic::Ordering;

const PASSWORD: &str = "correct horse battery";

/// `root` manages the server; `anna` has a password.
fn accounts() -> Accounts {
    let a = Accounts::open_memory().unwrap();
    for (login, admin) in [("root", true), ("anna", false)] {
        let invitation = a.add_user("test", login, "", admin).unwrap();
        a.accept_invitation(&invitation.secret, PASSWORD).unwrap();
    }
    a
}

fn sign_in(a: &Accounts, login: &str) -> (Identity, String) {
    let session = a.sign_in(login, PASSWORD).unwrap();
    (a.session(&session.secret).unwrap().unwrap(), session.secret)
}

fn wait(a: &Accounts, ms: i64) {
    a.skew.fetch_add(ms, Ordering::SeqCst);
}

fn refusal<T: std::fmt::Debug>(r: Result<T>) -> &'static str {
    r.unwrap_err().downcast::<Refused>().expect("a refusal").0
}

#[test]
fn an_invitation_works_once_and_for_a_time() {
    let a = accounts();
    let first = a.add_user("root", " Bob ", "Bob B.", false).unwrap();
    assert_eq!(first.login, "bob");
    assert!(refusal(a.accept_invitation(&first.secret, "short")).contains("12"));
    let session = a.accept_invitation(&first.secret, PASSWORD).unwrap();
    assert_eq!(
        (session.user.name.as_str(), session.user.invited),
        ("Bob B.", false)
    );
    assert!(refusal(a.accept_invitation(&first.secret, PASSWORD)).contains("no longer valid"));

    let late = a.invite("root", "bob").unwrap();
    wait(&a, INVITE_LIFE);
    assert!(a.accept_invitation(&late.secret, PASSWORD).is_err());

    let replaced = a.invite("root", "bob").unwrap();
    let last = a.invite("root", "bob").unwrap();
    assert!(a.accept_invitation(&replaced.secret, PASSWORD).is_err());
    assert!(a.accept_invitation(&last.secret, "another long password").is_ok());
    assert!(a.sign_in("bob", PASSWORD).is_err(), "the former password is gone");
}

#[test]
fn logins_are_unique_and_plain() {
    let a = accounts();
    assert!(refusal(a.add_user("root", "ANNA", "", false)).contains("taken"));
    for bad in ["", "-x", "a b", "a/b", "é", "a\nb", "<b>"] {
        assert!(a.add_user("root", bad, "", false).is_err(), "{bad:?}");
    }
}

#[test]
fn a_session_ends_with_time_sign_out_and_blocking() {
    let a = accounts();
    let (who, value) = sign_in(&a, "anna");
    assert_eq!(who.login(), "anna");
    a.sign_out(&who, &value).unwrap();
    assert!(a.session(&value).unwrap().is_none());

    let (_, value) = sign_in(&a, "anna");
    wait(&a, SESSION_LIFE);
    assert!(a.session(&value).unwrap().is_none());

    let (_, value) = sign_in(&a, "anna");
    a.set_active("root", "anna", false).unwrap();
    assert!(a.session(&value).unwrap().is_none());
    a.set_active("root", "anna", true).unwrap();
    assert!(
        a.session(&value).unwrap().is_none(),
        "an ended session does not come back"
    );
    assert!(a.session("").unwrap().is_none());
}

#[test]
fn nothing_secret_is_stored_in_clear() {
    let a = accounts();
    let (_, value) = sign_in(&a, "anna");
    let stored: String = a
        .conn()
        .query_row("SELECT group_concat(hash) FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert!(!stored.contains(&value));
}

#[test]
fn every_failed_sign_in_gives_the_same_answer() {
    let a = accounts();
    a.add_user("root", "invited", "", false).unwrap();
    a.add_user("root", "blocked", "", false).unwrap();
    a.set_active("root", "blocked", false).unwrap();
    for login in ["anna", "nobody", "invited", "blocked"] {
        assert_eq!(
            refusal(a.sign_in(login, "not the password")),
            "wrong login or password",
            "{login}"
        );
    }
    // Nor does the wait tell which ones exist.
    for login in ["anna", "nobody", "invited", "blocked"] {
        for _ in 1..FREE_FAILURES {
            assert!(refusal(a.sign_in(login, "guess")).starts_with("wrong"), "{login}");
        }
        assert!(
            refusal(a.sign_in(login, "guess")).starts_with("too many"),
            "{login}"
        );
    }
}

#[test]
fn cheap_refusals_are_recorded_up_to_a_limit() {
    let a = accounts();
    let count = || a.verify_journal().unwrap().entries;
    for _ in 0..FREE_FAILURES {
        a.sign_in("anna", "guess").unwrap_err();
    }
    let before = count();
    for _ in 0..REFUSALS_A_MINUTE * 2 {
        a.sign_in("anna", "guess").unwrap_err();
    }
    // The minute may turn during the test.
    let written = count() - before;
    assert!(written >= i64::from(REFUSALS_A_MINUTE), "{written}");
    let before = count();
    wait(&a, MINUTE);
    a.sign_in("nobody", "guess").unwrap_err();
    assert_eq!(count(), before + 1);
}

#[test]
fn a_password_changed_meanwhile_opens_nothing() {
    let a = accounts();
    let (who, _) = sign_in(&a, "anna");
    let checked = a.check_password("anna", PASSWORD).unwrap();
    a.change_password(&who, PASSWORD, "a brand new password").unwrap();
    let conn = a.conn();
    let (id, _) = known_user(&conn, "anna").unwrap();
    assert_eq!(refusal(still_current(&conn, id, &checked)), WRONG.0);
}

#[test]
fn guessing_slows_down_and_the_owner_gets_back_in() {
    let a = accounts();
    for _ in 0..FREE_FAILURES {
        assert!(refusal(a.sign_in("anna", "guess")).starts_with("wrong"));
    }
    assert!(refusal(a.sign_in("anna", PASSWORD)).starts_with("too many"));
    assert!(a.sign_in("root", PASSWORD).is_ok(), "others are not affected");
    wait(&a, MAX_WAIT);
    assert!(a.sign_in("anna", PASSWORD).is_ok());
    assert!(
        refusal(a.sign_in("anna", "guess")).starts_with("wrong"),
        "counted from zero"
    );
}

#[test]
fn a_typed_password_never_reaches_the_journal() {
    let a = accounts();
    assert!(a.sign_in(PASSWORD, "anna").is_err());
    let all = a
        .journal(&Filter {
            limit: 100,
            ..Default::default()
        })
        .unwrap();
    assert!(!journal::to_csv(&all).contains(PASSWORD));
    assert_eq!((all[0].actor.as_str(), all[0].outcome.as_str()), ("?", "refused"));
}

#[test]
fn changing_a_password_needs_the_current_one_and_ends_other_sessions() {
    let a = accounts();
    let (who, other) = sign_in(&a, "anna");
    assert!(a
        .change_password(&who, "wrong one", "a brand new password")
        .is_err());
    let session = a.change_password(&who, PASSWORD, "a brand new password").unwrap();
    assert!(a.session(&other).unwrap().is_none());
    assert!(a.session(&session.secret).unwrap().is_some());
    assert!(a.sign_in("anna", "a brand new password").is_ok());
}

#[test]
fn the_last_administrator_stays() {
    let a = accounts();
    assert!(refusal(a.set_active("root", "root", false)).contains("at least one"));
    assert!(refusal(a.set_server_admin("root", "root", false)).contains("at least one"));
    assert!(a.sign_in("root", PASSWORD).is_ok(), "nothing changed");
    a.set_server_admin("root", "anna", true).unwrap();
    a.set_active("anna", "root", false).unwrap();
}

#[test]
fn a_role_comes_from_the_person_or_from_a_group() {
    let a = accounts();
    let (mut who, _) = sign_in(&a, "anna");
    assert_eq!(a.role_in(&who, "brakes").unwrap(), None);
    a.set_role("root", SubjectKind::User, "Anna", "brakes", Some(Role::Reader))
        .unwrap();
    a.set_role(
        "root",
        SubjectKind::Group,
        "quality",
        "brakes",
        Some(Role::Reviewer),
    )
    .unwrap();
    a.set_role("root", SubjectKind::Group, "quality", "doors", Some(Role::Reader))
        .unwrap();
    assert_eq!(a.role_in(&who, "brakes").unwrap(), Some(Role::Reader));
    who.groups = vec!["other".into(), "quality".into()];
    assert_eq!(a.role_in(&who, "brakes").unwrap(), Some(Role::Reviewer));
    assert_eq!(a.roles(&who).unwrap().len(), 2);
    a.set_role("root", SubjectKind::User, "anna", "brakes", None)
        .unwrap();
    who.groups.clear();
    assert_eq!(a.role_in(&who, "brakes").unwrap(), None);
    assert!(a
        .set_role("root", SubjectKind::User, "ghost", "brakes", Some(Role::Reader))
        .is_err());
}

/// A group named like a person gives that person nothing.
#[test]
fn groups_and_people_are_apart() {
    let a = accounts();
    let (who, _) = sign_in(&a, "anna");
    a.set_role("root", SubjectKind::Group, "anna", "brakes", Some(Role::Admin))
        .unwrap();
    assert_eq!(a.role_in(&who, "brakes").unwrap(), None);
}

#[test]
fn a_server_administrator_has_no_role_by_default() {
    let a = accounts();
    let (root, _) = sign_in(&a, "root");
    assert!(root.is_server_admin());
    assert!(a.roles(&root).unwrap().is_empty());
}

#[test]
fn a_deleted_project_leaves_no_right_behind() {
    let a = accounts();
    a.set_role("root", SubjectKind::User, "anna", "brakes", Some(Role::Admin))
        .unwrap();
    let (who, _) = sign_in(&a, "anna");
    let token = a.create_token(&who, "ci", "brakes", Role::Reader, 30).unwrap();
    a.forget_project("root", "brakes").unwrap();
    assert_eq!(a.role_in(&who, "brakes").unwrap(), None);
    assert!(a.token(&token).unwrap().is_none());
}

#[test]
fn a_token_is_bound_to_a_project_a_role_and_its_owner() {
    let a = accounts();
    for project in ["brakes", "doors"] {
        a.set_role("root", SubjectKind::User, "anna", project, Some(Role::Author))
            .unwrap();
    }
    a.set_server_admin("root", "anna", true).unwrap();
    let (who, _) = sign_in(&a, "anna");
    assert!(refusal(a.create_token(&who, "ci", "brakes", Role::Reviewer, 30)).contains("more than you"));
    assert!(a.create_token(&who, "ci", "brakes", Role::Reader, 0).is_err());
    let value = a.create_token(&who, "ci", "brakes", Role::Reader, 30).unwrap();

    let script = a.token(&value).unwrap().unwrap();
    assert!(!script.is_server_admin());
    assert_eq!(a.role_in(&script, "brakes").unwrap(), Some(Role::Reader));
    assert_eq!(a.role_in(&script, "doors").unwrap(), None);
    a.set_role("root", SubjectKind::User, "anna", "brakes", None)
        .unwrap();
    assert_eq!(
        a.role_in(&script, "brakes").unwrap(),
        None,
        "it follows its owner"
    );

    let (root, _) = sign_in(&a, "root");
    let id = a.tokens(&who).unwrap()[0].id;
    assert!(a.revoke_token(&root, id).is_err(), "not theirs");
    a.revoke_token(&who, id).unwrap();
    assert!(a.token(&value).unwrap().is_none());
    assert!(a.session(&value).unwrap().is_none());
}

#[test]
fn a_token_loses_the_groups_of_an_owner_who_stays_away() {
    let a = accounts();
    a.set_role(
        "root",
        SubjectKind::Group,
        "quality",
        "brakes",
        Some(Role::Reviewer),
    )
    .unwrap();
    let enter = || {
        let groups = ["quality".to_string()];
        a.sign_in_external("https://id.example", "s-1", "zoe", "", &groups)
            .unwrap()
    };
    let who = a.session(&enter().secret).unwrap().unwrap();
    let value = a.create_token(&who, "ci", "brakes", Role::Reader, 366).unwrap();
    let role = || a.role_in(&a.token(&value).unwrap().unwrap(), "brakes").unwrap();
    assert_eq!(role(), Some(Role::Reader));
    wait(&a, TOKEN_GROUPS_LIFE);
    assert_eq!(role(), None);
    enter();
    assert_eq!(role(), Some(Role::Reader));
    // Out of the group: a session opened before does not bring it back.
    a.sign_in_external("https://id.example", "s-1", "zoe", "", &[])
        .unwrap();
    let late = a.create_token(&who, "late", "brakes", Role::Reader, 366).unwrap();
    for token in [&value, &late] {
        let script = a.token(token).unwrap().unwrap();
        assert_eq!(a.role_in(&script, "brakes").unwrap(), None);
    }
}

#[test]
fn a_token_expires() {
    let a = accounts();
    a.set_role("root", SubjectKind::User, "anna", "brakes", Some(Role::Author))
        .unwrap();
    let (who, _) = sign_in(&a, "anna");
    let value = a.create_token(&who, "ci", "brakes", Role::Reader, 1).unwrap();
    wait(&a, 24 * HOUR);
    assert!(a.token(&value).unwrap().is_none());
}

#[test]
fn the_identity_provider_names_people_by_subject() {
    let a = accounts();
    let groups = vec!["quality".to_string()];
    let enter =
        |subject: &str, login: &str| a.sign_in_external("https://id.example", subject, login, "Zoé", &groups);
    let session = enter("s-1", "zoe@example.org").unwrap();
    assert!(session.user.external && !session.user.invited);
    assert_eq!(a.session(&session.secret).unwrap().unwrap().groups, groups);
    assert_eq!(
        enter("s-1", "renamed").unwrap().user.login,
        "zoe@example.org",
        "same person"
    );
    assert!(refusal(enter("s-2", "zoe@example.org")).contains("already uses"));
    assert!(
        refusal(enter("s-3", "anna")).contains("already uses"),
        "a local account is not taken over"
    );
    assert!(refusal(a.invite("root", "zoe@example.org")).contains("identity provider"));
    a.set_active("root", "zoe@example.org", false).unwrap();
    assert!(refusal(enter("s-1", "zoe@example.org")).contains("blocked"));
}

#[test]
fn a_refused_change_leaves_no_trace_of_success() {
    let a = accounts();
    let before = a.verify_journal().unwrap().entries;
    assert!(a.set_active("root", "root", false).is_err());
    assert_eq!(a.verify_journal().unwrap().entries, before);
    a.set_role("root", SubjectKind::User, "anna", "brakes", Some(Role::Author))
        .unwrap();
    let last = a
        .journal(&Filter {
            limit: 1,
            ..Default::default()
        })
        .unwrap()
        .remove(0);
    assert_eq!(
        (
            last.actor.as_str(),
            last.action.as_str(),
            last.project.as_str(),
            last.target.as_str()
        ),
        ("root", "role.set", "brakes", "user anna: author")
    );
    assert_eq!(a.verify_journal().unwrap().broken_at, None);
}

#[cfg(unix)]
#[test]
fn the_file_is_private_and_two_processes_share_it() {
    use std::os::unix::fs::PermissionsExt as _;
    let path = std::env::temp_dir().join(format!("tg-accounts-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let (a, b) = (Accounts::open(&path).unwrap(), Accounts::open(&path).unwrap());
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // A copy that others can read is closed again.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    drop(Accounts::open(&path).unwrap());
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    std::thread::scope(|s| {
        for (store, name) in [(&a, "a"), (&b, "b")] {
            s.spawn(move || {
                for i in 0..20 {
                    store.add_user("test", &format!("{name}{i}"), "", false).unwrap();
                }
            });
        }
    });
    let v = b.verify_journal().unwrap();
    assert_eq!((v.entries, v.broken_at), (40, None));
    let _ = std::fs::remove_file(&path);
}
