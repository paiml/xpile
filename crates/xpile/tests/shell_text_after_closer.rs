//! Text after a closing `done` / `fi` is lowered or refused (#2472): accepted
//! input and its output print the same under `sh`, a refusal names its reason.

use std::process::Command;

fn sh(script: &str) -> Vec<u8> {
    let args = ["10", "sh", "-c", script];
    let out = Command::new("timeout").args(args).output().expect("run sh");
    assert!(out.status.success(), "{script}");
    out.stdout
}

fn check(name: &str, source: &str, reason: &str) {
    let path = format!("{}/{name}.sh", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, source).expect("write fixture");
    let out = Command::new(env!("CARGO_BIN_EXE_xpile"))
        .args(["transpile", &path, "--target", "shell"])
        .output()
        .expect("run xpile");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.success(), reason.is_empty(), "{source:?}: {err}");
    assert!(err.contains(reason), "{source:?}: {err}");
    if reason.is_empty() {
        let emitted = String::from_utf8(out.stdout).expect("utf-8");
        assert_eq!(sh(&emitted), sh(source), "{emitted}");
    }
}

macro_rules! cases {
    ($reason:literal; $($name:ident: $source:literal,)*) => {$(
        #[test]
        fn $name() {
            check(stringify!($name), $source, $reason);
        }
    )*};
}

cases! { "";
    after_done: "for i in 1 2; do echo $i; done; echo TAIL\n",
    after_fi: "if true; then\n  echo a\nfi; echo b\necho c\n",
    after_nested: "for i in 1 2; do\n  if true; then echo $i; fi; echo in\ndone; echo TAIL\n",
    chain: "while false; do :; done; until true; do :; done; for i in 1; do :; done; case a in a) echo A ;; esac\n",
    comment_after_done: "for i in 1; do echo $i; done # note; echo NO\n",
    comment_after_semicolon: "if true; then echo a; fi;# note; echo NO\n",
    comment_in_block: "for i in 1; do\n  if true; then echo a; fi # b; echo NO\ndone\n",
}
cases! { "trailing content";
    pipe: "for i in 1; do echo $i; done | cat\n",
    glued_pipe: "for i in 1; do echo $i; done|cat\n",
    glued_redirect: "for i in 1; do echo $i; done>f\n",
    glued_and_list: "if true; then echo a; fi&& echo b\n",
    nested_redirect: "for i in 1; do\n  if true; then :; fi>f\ndone\n",
    second_block_redirect: "if true; then :; fi; for i in 1; do :; done >f\n",
}
cases! { "";
    escaped_then_hash: "case a in a) echo a\\;#b; echo YES ;; esac\n",
    escaped_then_blank: "case a in a) echo x\\;# ; echo YES ;; esac\n",
    escaped_in_loop: "for i in 1; do echo x\\;# ; echo YES\ndone\n",
    braced_in_loop: "for i in 1; do echo ${x:-;#}; echo YES\ndone\n",
    escaped_brace: "for i in 1; do echo ${x:-\\};y}; echo YES\ndone\n",
    after_esac: "case a in a) :;; esac; echo x\n",
    two_cases: "case a in a) echo 1 ;; esac; case b in b) echo 2 ;; esac\n",
    commented_closer: "for i in 1; do echo $i # x; done; for j in 1; do echo NO\ndone\n",
    glued_comment: "for i in 1; do echo $i;# x; done; for j in 1; do echo NO\ndone\n",
}
cases! { "trailing content";
    esac_pipe: "case a in a) echo x ;; esac | cat\n",
    esac_redirect: "case a in a) echo x ;; esac >f\n",
}
cases! { "cannot follow"; empty_command: "for i in 1; do :; done;; echo x\n", }
