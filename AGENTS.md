# Conite agent notes

## Never push without explicit approval

Never run `git push`, push tags, force-push, create or update a GitHub release, or perform
any other remote write unless the user explicitly says to push in the current message.

- Local edits and local commits are allowed.
- Tagging locally is fine, but pushing a tag publishes a release and counts as a push.
- A previous approval to push does not carry over to later changes.
- When work is ready, stop and ask before pushing.
