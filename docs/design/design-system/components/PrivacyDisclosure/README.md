# PrivacyDisclosure

How Turnlilt asks before sending text anywhere, and how it says where processing happens. Built from a native sheet, the meeting menu and InlineMessage.

## Always on this Mac
Audio capture, speech recognition and the stored notes, transcripts and recordings never leave the Mac. Say so wherever processing is discussed.

## The review
A native sheet, shown the first time remote suggestions are chosen for a meeting (or when its permission has expired). It states, in plain words:
- **Destination:** the provider’s name and what it is used for (“Suggestions in Payments Platform”).
- **Shared:** the categories of text that may be sent (“Relevant transcript excerpts”, “Approved Folder context”).
- **Not shared:** what never leaves (“Audio and recordings”, “Other meetings and Folders”).
- **Duration:** how long the permission lasts; default “This meeting only”.
- **Continuing locally:** the default button **Use On-Device Only** (Return); **Allow** is the other button.

Treat the example copy as content, not a form to reproduce. Use a disclosure for further detail rather than a longer sheet.

## States
| State | Level | Words |
|---|---|---|
| On-device | Info | “Suggestions run on this Mac.” |
| Remote allowed | Info | “Remote suggestions on for this meeting · [Provider]” + **Turn Off** |
| Permission required | Info | “Remote suggestions need your permission for this meeting.” + **Review…** |
| Permission denied | Info | “Using on-device suggestions.” |
| Permission revoked | Warning | “Remote suggestions stopped. Recording and transcription continue on this Mac.” |
| Remote processing unavailable | Warning | “Remote suggestions aren’t available. Recording and transcription continue on this Mac.” + **Try Again** |

## Rules
- Never a mandatory privacy dialog before every meeting; on-device needs no review.
- Configuring a provider in Settings never grants permission; each destination and purpose is allowed separately. Ask has its own permission and never inherits one from live suggestions (*AskField*).
- Never imply that text already sent can be recalled, that the provider stores nothing unless that is verified, or that disconnecting a provider deletes local notes or recordings.
- When permission ends, say what continues on this Mac.

## Validation
Participants: whether people can say, after the review, where text goes, what is not shared and for how long. Native: sheet size at large text sizes.
