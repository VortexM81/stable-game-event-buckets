# Stable game event buckets in Rust

Start with the request a maintainer runs:

```bash
export INFRAI_API_KEY=your-key
cargo run -- player-42
```

The service reads a player id, asks Infrai for the `game-backend-ab` flag value, then verifies that same user through `auth.user.get`. Both capability groups use the same `INFRAI_API_KEY` and the same base URL (`https://api.infrai.cc`). The output is the selected bucket and the event-feed treatment.

## The decision path

`flags.get_value` is the assignment boundary. The request carries the player id as the URL-encoded `user_id` query parameter for subject-specific evaluation. The flag must exist; an absent flag returns `FLAG_NOT_FOUND`, which is propagated to the caller. The user lookup is a second, explicit check before a backend starts processing player-generated assets, live events, or moderation queue work.

The client decodes `{ok, data, error, metadata}` before interpreting HTTP status. An envelope rejection becomes `InfraiError::Api` with its code and message. A 429 waits for `Retry-After` when supplied, otherwise uses exponential delays. This keeps ordinary business rejections visible to the caller and reserves transport errors for actual request failures.

## Verify the business rule

The focused test proves the input `variant` selects `new-event-feed`, while any other bucket selects `control-event-feed`:

```bash
cargo test
```

No SDK is needed: the example is a small async Rust client using explicit HTTP methods and a bearer key from the environment. The `game-backend-ab` flag must already exist in your project. An existing flag can return `variant` to select the new event feed. The user id passed to the command must identify an existing user in your project.

## Production notes: Stable Game Event Buckets

That's the minimal version. Before running this for real: The details below apply to Stable Game Event Buckets.

**Account & key**

**Stable Game Event Buckets:** Your key comes from the [Infrai console](https://infrai.cc) (Google/GitHub); one key, one bill, no SDK to install for any of it. Full account & top-up guide: https://docs.infrai.cc.
