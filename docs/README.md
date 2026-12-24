# Turnlilt design guide

The [v1.2 decisions](design/README.md#v12-decisions) record the accepted experience. [Open differences](design/README.md#open-differences) lists what the screens do not show yet. Runtime behavior still needs evidence. Start with the decision you need to make.

| Question | Authority |
| --- | --- |
| What should a participant experience before, during and after a call? | [Product requirements and acceptance scenarios](product-design.md) |
| How do personal style, project knowledge and meeting history interact? | [Speaking preferences](product-design.md#speaking-preferences), [context resolution](lld.md#context-resolution) and [confirmed decisions](architecture/project-sources.md#project-decisions). |
| What should each screen look like, and where does the design depart from these documents? | [Design snapshot](design/README.md), a copy of the claude.ai artifacts. It does not decide behavior. |
| Which decisions are settled, and what did the upstream projects demonstrate? | [Architecture decisions](decisions/README.md), [meeting app reviews](references.md) and [TablePro shared core](references.md#tablepro-shared-core-and-native-clients). Source review does not establish runtime behavior. |
| Who owns a request, window or write? | [Architecture](hla.md) and [shared records and presentation](lld.md) |
| What belongs in Rust, Swift or the bridge? | [Platform boundary and repository layout](architecture/platform-boundary.md) and [cross-platform evidence](verification.md#portable-core-and-native-evidence) |
| When do inputs open, close or switch? | [Session lifecycle](architecture/session-lifecycle.md) |
| How would a Folder get a Project Brief? (deferred) | [Research and corrections](architecture/project-sources.md#project-brief) and [permission and cost limits](architecture/disclosure.md#project-research-grants) |
| Which project sources can support a reply? | [Project sources](architecture/project-sources.md) |
| What can leave this Mac, and what does cancellation mean? | [Disclosure and request control](architecture/disclosure.md) |
| Who should respond, and when should the panel stay quiet? | [Conversation intelligence](conversation-intelligence.md) defines the proposed policy for timing, context and evidence. |
| How do we know a suggestion helped? | [Agent evaluation](agent-evaluation.md) separates placement, usefulness and safety. |
| What counts as proof? | [Verification guide](verification.md) |
| What may we work on next? | [Delivery plan and sprint reviews](../plans/261215-1455-turnlilt/plan.md) and [coding-agent instructions](../AGENTS.md) |

Keep proposed behavior here and progress in the plan. If a test contradicts a design decision, attach the result to the item and reopen the decision before changing the contract. Add build and deployment instructions only once a signed build demonstrates them.

This line probes the merge gate and is not for merge.
