---
title: Avoid repeated agent summaries in task conversations
type: fix
---

Task conversations hide summaries already shown in streamed chunks from the same execution. Summaries remain visible when streaming is absent or their text contains content not shown in the chunks, including differences caused by truncation or redaction.
