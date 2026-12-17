# PrivacyDisclosure

How Turnlilt asks before sending text anywhere, and how it says where processing happens. Built from native sheets, the meeting menu and InlineMessage.

## What is local
> Audio stays on this Mac. Speech recognition runs here. Only text you approve can be sent to a service.

Capture, recognition and stored notes, transcripts and audio are local. No audio ever goes to a provider. Setting up a provider in Settings grants nothing. Never say that transcripts or notes never leave the Mac (approved excerpts can), and never promise that sent text can be recalled.

## Review 1 · Live suggestions (per recording)
A native sheet, opened from the **Suggestions** row of the start summary (*MeetingLifecycle*) before **Start Meeting**:
- **Destination:** the provider’s name. **Purpose:** “Suggesting replies during this recording”.
- **Shared:** the categories of text: transcript excerpts from this recording and any approved excerpts from the Folder’s context. **Not shared:** audio; earlier recordings, other Folders and Spaces.
- **Duration:** “This recording only”.
- Buttons: **Allow** and **Use On-Device Only** (default, Return).

Rules: a recording started on this Mac can’t turn remote mid-recording. A broader scope, a new destination or renewed permission after revoking needs a fresh recording and a fresh review. Earlier content is never sent retroactively. **Turn Off Remote Suggestions** (meeting menu) cancels pending requests at once; recording and transcription continue locally.

## Review 2 · Remote Ask (per question)
Only when the question can’t be answered on this Mac. Prefer local processing whenever it is available, and never imply that every question needs a network connection.
- **Question** as typed, **Destination**, **Purpose** (“Answering this question”), **Shared:** the permitted excerpts per source meeting (“Weekly Sync, 12 Dec · 3 excerpts”), only from meetings the user can open in the chosen scope, never across Spaces.
- **Duration:** “This question only”. Each follow-up is a new request with its own review; a live-suggestions approval is never reused.
- Buttons: **Send** and **Cancel** (default). Cancel sends nothing.

## States
| State | Level | Words |
|---|---|---|
| On-device | Info | “Suggestions run on this Mac.” |
| Remote allowed | Info | “Remote suggestions on · [Provider]”, “This recording only.” + **Turn Off Remote Suggestions** |
| Review before Start | Info | “[Provider] needs your approval before Start.” + **Review…** |
| Started on this Mac | Info | “Remote suggestions are off for this recording. To use them, start a new recording.” |
| Turned off or revoked | Warning | “Remote suggestions stopped. Pending requests were cancelled. Recording and transcription continue on this Mac.” |
| Remote processing unavailable | Warning | “Remote suggestions aren’t available. Recording and transcription continue on this Mac.” |

## Rules
- No privacy dialog before every meeting; on-device needs no review.
- Allow and Send are never default buttons.
- Disconnecting a provider never deletes local notes or recordings; say so where a provider is removed.

## Validation
Participants: whether people can say, after each review, where text goes, what is not shared and for how long. Native: sheet size at large text sizes; cancelling pending requests.
