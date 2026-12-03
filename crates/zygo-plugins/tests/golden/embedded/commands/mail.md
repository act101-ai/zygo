---
description: "Unread mail of this workspace's members; /zygo:mail lists only"
argument-hint: "[ls [<name>]]"
disable-model-invocation: true
---
zygo handles /zygo:mail before the model sees it. If this text reaches you, the arguments are: $ARGUMENTS
If they are empty or their first word is ls, run: zygo mail ls $ARGUMENTS (take out that first ls, so that ls is not given twice). For any other first word, do not run zygo: tell the user that /zygo:mail only lists, and that send and read are MCP tools (mail_send and mail_read).
