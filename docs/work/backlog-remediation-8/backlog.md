# Backlog

Findings of backlog-remediation-8 that the program does not fix.

- §19 scenario #13 at full size has no walk: a native walk of 1200 messages (four sync passes) took 36–47 s, over the 10 s test limit (F10, 2026-12-10); the scaled binary walk `no_mail_content_after_import_and_prune_cap` (520 messages) checks it. [plugins/zygo-mail/tests/no_content.rs:1]
