# Video calls, part 2: the «Видеозвонки» menu and conferences — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A staff member opens «Видеозвонки», ticks up to five people (colleagues, and at most one patient under the chat's rules) and rings them all at once; anyone of staff in a running call adds one more person («Добавить участника», e.g. an interpreter as the third); the page shows the call running now and my 30 most recent calls.

**Architecture:** No new service and no new capability. The call row gets a third kind `group`; one access rule (generalised from the direct call's `participant_may_stay`) decides create, add, join and every reconcile tick. Staff ↔ staff needs only an active account and `video_calls.use` on both sides; the chat's role pairs no longer apply to calls (owner's decision of 14.12.2026), so two colleagues who cannot chat can still call each other from the menu. Everything involving a patient keeps the chat rule between each staff participant and that patient. Leave/decline/close rules become kind-independent; only "reuse the open call of the same two people" stays `direct`-only. The browser keeps one store; the new page and the overlay's add dialog share one people picker fed by the new `GET /video-calls/callable`.

**Tech Stack:** Rust/axum/sqlx (runtime `sqlx::query`), Postgres; React 19/TypeScript, existing `livekit-client`; no new crate, no new frontend package.

**Spec:** `docs/superpowers/specs/2026-12-13-video-calls-design.md`, section «Доповнення 14.12.2026: меню «Видеозвонки» і конференції» (the authority for every rule below), and «Плани реалізації», item 2.

**Order of execution:** Tasks 1 → 7, strictly. Task 1 keeps the old request body (`peer_user_id`) working, so the unchanged chat button works until Task 6.

**Out of this plan:** online appointments (kind `appointment`), leads, any portal menu or call list for patients, recording, scheduling a conference for later, several representatives of one patient or several patients in one call, retention purge (plan 5).

## Global Constraints

Binding project rules (verbatim):

- UI texts in Russian and German for staff (portal: DE/RU/EN/ES — only where a portal string is new), never Ukrainian in the UI;
- no explanatory helper texts in the UI;
- states and actions in words, icons only when there is no room;
- no thick coloured left borders;
- primary action buttons filled;
- every server rule enforced on the server (hiding a control is not access control);
- no new manual `INSERT INTO audit_log` (use the existing audited close/change paths);
- runtime `sqlx::query` as the neighbours do;
- no names, room names or tokens in logs;
- synthetic fixtures only;
- no new frontend packages;
- documentation in Ukrainian;
- tests targeted (TDD, the WSL gate from environment.md), no full e2e runs.

Limits as built (do not change): 6 people per call (`access::MAX_PEOPLE_PER_CALL`; the 7th present person gets 409 `video_call_full` at join), LiveKit `room.max_participants: 8`; token 120 s; ring 45 s on screen (`RING_WINDOW_MS`); call at most 4 h; unentered call closed after 5 min; no-answer rule 2 min from the first staff join; 60 s grace after the last staff member left; reconcile every 60 s; poll every 10 s while ringing or waiting.

Machine rules (from `.superpowers/sdd/2026-12-13-video-calls-1-chat-call/environment.md`, which wins on any conflict):

- Work only in the worktree `C:\Users\oleks\Developer\gmed\.claude\worktrees\video-consultations-patients-ace2a1`; commit there, stage by path (`git add -- <paths>`), never push, never `git stash`. Last line of every commit message: the `Co-Authored-By:` line of your own instructions.
- **Rust gate (WSL only).** Write the commands into `~/gmed-video-gate.sh` inside WSL with `GMED_CI_DIR=$HOME/gmed-ci-video GMED_CI_PG_PORT=55531 CARGO_BUILD_JOBS=6`, taking one of `~/gmed-gate-0.lock` / `~/gmed-gate-1.lock` by polling both with `flock -n` every 15 s; start it with `setsid -f bash ~/gmed-video-gate.sh > ~/gmed-ci-video/gate.log 2>&1` and poll the log for your own end marker `gate-exit=$?`. Lines used below:
  `bash scripts/ci-local.sh test -- -p gmed-server --test platform_ops_suite video_conference_api` (new conference tests),
  `bash scripts/ci-local.sh test -- -p gmed-server --test platform_ops_suite video_calls_api` (plan 1's tests, must stay green),
  `bash scripts/ci-local.sh test -- -p gmed-server --lib video::` (unit tests),
  `bash scripts/ci-local.sh clippy`.
  `cargo fmt --all -- --check` runs natively in Git Bash.
- **Frontend** from `frontend/` in Git Bash after `export PATH="/c/Users/oleks/AppData/Roaming/fnm/node-versions/v26.13.1/installation:$PATH"`: tests `node node_modules/vitest/vitest.mjs run <paths>`, typecheck `node node_modules/typescript7/bin/tsc -b`, lint `node node_modules/eslint/bin/eslint.js <files>`. No `npm install`; never the full vitest or e2e suite.
- **New server test module** `crates/server/tests/video_conference_api.rs`, declared as `mod video_conference_api;` in `crates/server/tests/platform_ops_suite.rs` next to `mod video_calls_api;` (or it never runs). The helpers it needs from `video_calls_api.rs` become `pub(crate)` there, with no behaviour change; use them as `crate::video_calls_api::…`:
  - setup and seeding: `VideoTest` and its fields, `FakeLiveKit` and its fields, `video_test`, `video_test_with_mail`, `unique_tag`, `seed_user`, `seed_patient`, `seed_patient_assignment`, `revoke_assignment`, `sign_in`, `patient_case` / `PatientCase`;
  - requests: `call_api`, `call_id_of`, `join`, `view_of`;
  - getting people present: `connected_call`, `send_webhook`, `participant_event`, `room_name`;
  - assertions: `end_state`, `call_count`, `call_events`, `events_of`, `call_notices`, `audit_count`, `participant_state`, `removed_identities`;
  - mail: `start_fake_mail_api`, `FakeMailApi`.
- The interpreter passes the chat rule towards a patient with one active `patient_assignments` row (`patients.view` plus `has_active_patient_assignment`); fixtures assign with `seed_patient_assignment`.

## Review Focus

1. **A patient put into a call by staff who may not talk with them.** A manager without an assignment calls a colleague plus a patient; or an assigned manager adds Billing to a call with a patient; or a staff-only conference adds a patient while one staff participant is not assigned. Each is refused as a whole with `refused_user_ids`, and nothing is created or changed. Tests in Task 1 (`the_whole_request_is_refused_when_one_invitee_is_not_allowed`, `staff_who_may_not_talk_with_the_patient_refuse_the_request`) and Task 2 (`adding_a_patient_sets_the_calls_patient_and_checks_every_staff_member`).
2. **A patient added to a call containing a staff member who may not talk to patients, or such a staff member added to a call with a patient.** Since colleagues call any colleague (owner's decision), an IT admin ↔ CEO call is legal; adding a patient to it, or adding Billing / IT admin to a manager↔patient call, must be refused with `refused_user_ids` and change nothing. Also: `GET /video-calls/callable` never lists a portal login the caller may not chat with. Tests `it_admin_cannot_call_with_a_patient` (Task 1), `staff_who_may_not_talk_with_patients_cannot_be_added_to_a_patient_call` and `adding_a_patient_sets_the_calls_patient_and_checks_every_staff_member` (Task 2), `callable_never_lists_patients_the_caller_may_not_call` (Task 3).
3. **The seventh person.** Six invitees are refused at create; the seventh non-declined participant at add; the seventh present person at join, as built. Tests `six_people_is_the_limit_at_create` (Task 1), `the_seventh_person_cannot_be_added` (Task 2), the existing unit test `the_seventh_person_finds_the_room_full`.
4. **A refused or removed person learns who else is in the call.** A refused invitee gets no row, no event and no notice, and `GET /video-calls/{id}` answers 404. A participant who lost access (reconciler) no longer reads the open call, nor sees it in `/active`, so names added after them stay hidden. Tests `the_whole_request_is_refused_when_one_invitee_is_not_allowed` (Task 1), `a_participant_who_lost_access_no_longer_reads_the_call` (Task 2).
5. **The last invitee declines.** One decline keeps the conference open. Only when every invitee except the caller has declined, and none of them ever entered, is the call closed as `declined`, with no missed notices. The caller alone hanging up closes it at once as `missed`. Tests `one_decline_in_a_conference_keeps_the_call_open`, `the_last_invitee_declining_closes_the_conference_as_declined`, `the_caller_hanging_up_alone_closes_the_conference_as_missed` (Task 2).
6. **The cabinet closes mid-conference, and add races with end.**
   - Cabinet: within one tick, staff not kept in the closed cabinet's chat are disconnected. Staff who are kept, and the patient, stay.
   - Race: an add running at the same moment as «Завершить для всех» is serialised on the call row lock. The add either answers 409 `video_call_ended`, or it committed first, in which case the close removes its invitation and no ring follows for the ended call.
   - Tests: `a_closed_cabinet_mid_conference_removes_only_staff_not_kept` and `add_and_end_at_once_leave_no_invitation_for_an_ended_call` (Task 2).

---

### Task 1: Group kind, create with several invitees, one access rule

**Files:**
- Create: `migrations/20261214100000_video_calls_group_kind.sql`, `crates/server/tests/video_conference_api.rs`
- Modify: `crates/server/src/video/calls.rs`, `crates/server/src/video/access.rs`, `crates/server/tests/platform_ops_suite.rs`, `crates/server/tests/video_calls_api.rs` (helpers `pub(crate)` only)

**Migration:** `ALTER TABLE video_calls DROP CONSTRAINT IF EXISTS video_calls_kind_check;` then `ADD CONSTRAINT video_calls_kind_check CHECK (kind IN ('direct', 'appointment', 'group'))`. Before writing it, confirm the generated name against the gate's Postgres (`\d video_calls`); a header comment cites the spec addendum. Nothing else changes.

**Interfaces — Consumes:** `messages::ensure_message_peer_write_access(state, auth, peer_id, explicit_patient_id) -> Result<Option<Uuid>, Response>`, `messages::load_active_peer`, `access::cabinet_allows_direct_call`, `lifecycle::{lock_call, new_room_name, CALL_COLUMNS}`.

**Interfaces — Produces:**
- `POST /api/v1/video-calls` body `{ "user_ids": ["uuid", …], "patient_id"?: "uuid" }`. The legacy `{ "peer_user_id": "uuid", "patient_id"? }` is read as `user_ids: [peer_user_id]`.
  - One invitee: kind `direct`, today's path and reuse (201 new, 200 the open one).
  - 2–5 invitees: kind `group`, always 201 with a new call.
  - Response `CallView` unchanged (`kind` may now be `"group"`).
- Errors, in this order, the same for one and for several invitees:
  1. 403 missing `video_calls.use`.
  2. 422 `video_call_invalid_invitees` (empty, own id, duplicate).
  3. 422 `video_call_too_many_people` (more than 5).
  4. 422 `video_call_one_patient_only` (two portal logins).
  5. The chat's own 422 `patient_context_required` and 423 (restricted record) for the portal invitee, unchanged.
  6. 403 `{ "code": "video_call_invitees_not_allowed", "message": "…", "refused_user_ids": ["uuid", …] }`. Nothing is created. Each person whose check fails is listed:
     - the chat's 403 or 404 towards them;
     - an unknown or inactive id;
     - a failed `person_may_take_part`;
     - for the portal invitee, `cabinet_allows_direct_call` false for the caller.

     Plan 1's create tests assert the 403 status only, so they stay valid. `video_call_not_allowed` stays the code of a refused join.
- `calls::invitees_of(user_ids: &[Uuid], peer_user_id: Option<Uuid>, caller: Uuid) -> Result<Vec<Uuid>, &'static str>`: pure; returns the error code.
- `access::MAX_INVITEES: usize = MAX_PEOPLE_PER_CALL - 1`.
- `access::CallParties { patient_id: Option<Uuid>, portal_user_id: Option<Uuid>, initiator: Option<Uuid>, staff: Vec<Uuid> }` and `access::load_parties(state: &AppState, call: &CallRow) -> Result<CallParties, Response>`.
- `access::person_may_take_part(state: &AppState, parties: &CallParties, user_id: Uuid, role: Role, inviter: Option<Uuid>) -> Result<bool, Response>`:
  - **staff:** an active non-patient account holding `video_calls.use` (owner's decision: no `staff_roles_may_chat`, no check towards `inviter` or `initiator`; `inviter` stays in the signature for the patient branch and the view). When `patient_id` is set, the chat rule towards `portal_user_id` with that `patient_id` must resolve exactly that `patient_id`, and `cabinet_allows_direct_call(patient_id, user_id)` must hold, so Billing, Sales, CEO Assistant and IT admin never sit in a call with a patient (`can_have_patient_chat`).
  - **create, staff invitees:** the direct path no longer runs `ensure_message_peer_write_access` for a staff peer; only a portal invitee goes through the chat rule (errors 5 and 6 above). The chat button and the chat's own rules are untouched.
  - Today every staff role holds `video_calls.use` (capability snapshot: same row as `chat.use`); only `patient` lacks it. The capability stays the only staff gate.
  - **portal login:** the chat rule towards at least one id of `parties.staff` resolves `patient_id`.
  - Every chat rule runs through the synthetic `AuthUser` already used by `participant_may_stay`. A 4xx from the chat rule is `false`; only a 5xx is `Err`.
- `access::participant_may_stay(state, call, user_id, role)`: the account and session check as built, then `load_parties` and `person_may_take_part` with `inviter` = the person's own `video_call_participants.invited_by`. The `let [other] = …` two-person restriction goes.
- Audit `video_call_created` context: `{ call_id, invitee_user_ids, patient_id }` (the direct path keeps `peer_user_id` as well, for old readers).

- [ ] Step 1: Failing tests in `video_conference_api.rs`:
  - `a_manager_calls_two_colleagues_and_one_group_call_rings_both`: 201, `kind == "group"`, 3 participants. After the manager's join, exactly one `video_call.ringing` whose `target_users` are the two colleagues, and two `video_call_invite` notices.
  - `one_invitee_still_makes_a_direct_call_that_is_reused`: `user_ids: [x]` gives `kind == "direct"`. A second request gives 200 with the same id; the legacy `peer_user_id` body does too.
  - `a_conference_is_never_reused`: two identical 2-invitee requests give two ids.
  - `the_whole_request_is_refused_when_one_invitee_is_not_allowed`: a colleague plus an unassigned patient give 403 with `refused_user_ids == [patient]`. `call_count` is unchanged for all three; no `realtime_events` row for any of them; the patient's `GET /video-calls/active` is empty.
  - `staff_who_may_not_talk_with_the_patient_refuse_the_request`: manager plus assigned patient plus Billing gives a refusal listing Billing only. Manager plus assigned patient plus an assigned interpreter gives 201.
  - `it_admin_may_call_an_interpreter_in_a_conference`: IT admin calls the CEO and an interpreter; 201, `kind == "group"`.
  - `a_one_to_one_call_from_the_menu_between_staff_who_cannot_chat`: IT admin calls an interpreter alone with `user_ids: [interpreter]`; 201, `kind == "direct"`; the interpreter's join gets a token. Their chat `POST /messages` stays refused (chat unchanged).
  - `it_admin_cannot_call_with_a_patient`: IT admin plus the manager's assigned patient gives 403 `refused_user_ids == [portal login]`; manager plus that patient plus IT admin gives `refused_user_ids == [it_admin]`.
  - `an_inactive_colleague_is_refused`: a deactivated colleague next to an active one gives 403 listing the deactivated id only.
  - Unit test in `access.rs`: `a_staff_role_without_video_calls_use_may_not_take_part` on the pure role/capability check (no staff role lacks the capability today, so this is the only way to pin the gate).
  - Plan 1's `it_admin_may_call_the_ceo_but_not_an_interpreter` in `video_calls_api.rs` is updated in this task: the interpreter part now expects 201 (owner's decision). It is the only plan-1 test that changes.
  - `a_closed_cabinet_refuses_staff_not_kept_in_the_chat`: closed cabinet keeping the manager only; manager plus patient plus an assigned interpreter; refused `[interpreter]`. The interpreter calling the same patient alone is refused with `refused_user_ids == [portal login]`.
  - `an_unknown_invitee_is_listed_not_404`: a random UUID next to a colleague gives 403 listing the random id only.
  - `six_people_is_the_limit_at_create`: 5 invitees give 201; 6 give 422 `video_call_too_many_people`.
  - `invalid_invitee_lists_are_refused`: empty, own id and a duplicate each give 422 `video_call_invalid_invitees`.
  - `two_portal_logins_are_refused`: 422 `video_call_one_patient_only`.
  - `a_parent_of_two_children_needs_the_patient_context_in_a_conference`: no `patient_id` gives 422 `patient_context_required`; with child B's id, 201 and `patient_id == B`.
  - `every_participant_of_a_conference_gets_a_token`:
    - the patient's join before staff gives 409 `video_call_waiting_for_staff`;
    - then each of 3 people gets 200;
    - all tokens name the same room, each with its own `sub`.
  - Unit test in `calls.rs`: `invitee_lists_are_validated` on `invitees_of`.
- [ ] Step 2: Gate with the `video_conference_api` and `--lib video::` lines → FAIL.
- [ ] Step 3: Implement.
- [ ] Step 4: Gate with all four lines (the `video_calls_api` line must stay green, with only the IT admin test changed as above) → PASS; `cargo fmt --all -- --check`.
- [ ] Step 5: Commit `feat(video): conference calls with several invitees under one access rule`.

### Task 2: «Добавить участника», decline and close rules for conferences

**Files:**
- Modify: `crates/server/src/video/calls.rs`, `crates/server/src/video/lifecycle.rs`, `crates/server/src/video/notify.rs`
- Test: `crates/server/tests/video_conference_api.rs`

**Interfaces — Consumes:** Task 1 (`person_may_take_part`, `load_parties`, `CallParties`).

**Interfaces — Produces:**
- `POST /api/v1/video-calls/{call_id}/participants` body `{ "user_id": "uuid", "patient_id"?: "uuid" }` → 200 `CallView` (for the adder).
  - **Order of checks:**
    1. 503 `video_not_configured`.
    2. 404 for a non-participant.
    3. 403 when not staff or no `video_calls.use`.
    4. Under `lock_call`, in one transaction:
       - 409 `video_call_ended`;
       - 403 `video_call_not_present` (the adder has no open presence row);
       - 409 `video_call_already_invited`;
       - 409 `video_call_full` (6 participants without `declined_at`);
       - 422 `video_call_one_patient_only`;
       - the chat's 422/423;
       - 403 `video_call_invitees_not_allowed` with `refused_user_ids`.
  - **The added person** must pass `person_may_take_part` with `inviter` = the adder.
  - **Adding a portal login to a call without a patient:**
    - the patient is resolved by the adder's chat rule;
    - every staff participant must pass `person_may_take_part` against the new parties (the failures are listed);
    - `video_calls.patient_id` is set.
  - **A `direct` call** becomes `kind = 'group'`.
  - The insert has `invited_by` = the adder. Audit `video_call_participant_added` `{ call_id, user_id, patient_id }` goes through `audit::write_in_transaction`.
  - **After the commit:** `notify::ring_added`, then `video_call.updated` to all.
- `notify::ring_added(state: &AppState, call_id: Uuid, adder: Uuid, invitee: Uuid)`: for the invitee only, and only while the call is open (`write_invitations`' `FOR SHARE` pattern):
  - one `video_call.ringing` targeted at them;
  - one `video_call_invite` notice with `params.caller_name` = the adder's name, and for a portal login `patient_id` = the call's patient (a closed cabinet gets no notice);
  - for a portal login, the one invitation e-mail per call (`send_invite_email`).
- Decline (`decline_call`): after marking, when every participant other than `created_by` has `declined_at` and none of them has ever had a presence row, the call closes as `EndReason::Declined` (actor = the decliner) in the same transaction. Otherwise audit `video_call_declined` and `video_call.updated` (the existing non-direct branch). Either way the decliner's own `video_call_invite` row is deleted after the commit (`notification.deleted` to them). `CallRow::is_direct()` is no longer used there.
- `ParticipantView` gains `invited_by: Option<Uuid>` (the participant row's `invited_by`), so the browser names who invited me.
- `lifecycle::record_leave(.., None, ..)`: the "nobody connected any more → close at once (`missed` if nobody else ever entered, else `completed`)" rule applies to every kind; `Some(session_id)` still never closes.
- Visibility: `GET /video-calls/{id}` of an open call answers 404, and `GET /video-calls/active` omits a call, when `participant_may_stay` is false for the viewer. Ended calls are unaffected.

- [ ] Step 1: Failing tests:
  - `a_present_staff_member_adds_an_interpreter_and_only_the_interpreter_rings`: a direct manager↔patient call, both present; add the assigned interpreter. Expect:
    - 200 and `kind == "group"`;
    - one new `video_call.ringing` targeting the interpreter only;
    - one new `video_call_invite` notice, for the interpreter;
    - the patient gets no new notice and no second e-mail;
    - `audit_count(.., "video_call_participant_added") == 1`.
  - `a_direct_call_with_a_third_person_is_no_longer_reused`: after the add, `POST /video-calls` with `user_ids: [patient]` gives 201 with a new id.
  - `only_a_present_staff_member_may_add`: the patient gives 403; an invited staff member who is not present gives 403 `video_call_not_present`; a stranger gives 404.
  - `adding_a_patient_sets_the_calls_patient_and_checks_every_staff_member`: manager plus interpreter (both assigned) add the patient, giving 200 and the call's `patient_id` set. Manager plus Billing add the patient, giving 403 `refused_user_ids == [billing]` with `patient_id` still NULL and no new participant. The same with IT admin instead of Billing.
  - `staff_who_may_not_talk_with_patients_cannot_be_added_to_a_patient_call`: in a manager↔patient call, adding Billing or IT admin gives 403 `refused_user_ids == [that person]`; adding the CEO gives 200.
  - `any_colleague_may_be_added_to_a_staff_call`: in an IT admin↔CEO call, adding an interpreter gives 200.
  - `the_seventh_person_cannot_be_added`: 6 participants give 409 `video_call_full`; after one of them declines, the add gives 200.
  - `an_existing_participant_cannot_be_added_again`: 409 `video_call_already_invited`.
  - `adding_to_an_ended_call_is_refused`: 409 `video_call_ended`.
  - `add_and_end_at_once_leave_no_invitation_for_an_ended_call`: add and end in `tokio::join!`. Afterwards the call is ended, no `video_call_invite` row exists for the added person, and the add answered 200 or 409.
  - `one_decline_in_a_conference_keeps_the_call_open`: open; the decliner's state is `declined`; `audit_count(.., "video_call_declined") == 1`; the decliner has no `video_call_invite` row left, the other invitee still has one.
  - `the_view_names_who_invited_each_person`: after the add, the interpreter's `invited_by` is the adder and the patient's is the initiator.
  - `the_last_invitee_declining_closes_the_conference_as_declined`: `end_reason == "declined"`; no `video_call_missed` notice.
  - `the_caller_hanging_up_alone_closes_the_conference_as_missed`: closed at once, `missed`.
  - `a_conference_goes_on_after_one_person_leaves`: 3 present, one leaves; the call is still open.
  - `the_third_invitee_who_never_answered_gets_a_missed_notice`: A and B talk, C never enters; after «Завершить для всех» C has one `video_call_missed` and B none.
  - `a_closed_cabinet_mid_conference_removes_only_staff_not_kept`: manager kept, interpreter not; after one reconcile tick, `remove_participant` is called for the interpreter only, the manager and the patient stay present, and there is one `video_call_participant_removed` (`access_lost`).
  - `a_participant_who_lost_access_no_longer_reads_the_call`: revoke the interpreter's assignment. Their `GET /video-calls/{id}` gives 404 and their `/active` is empty, while the manager still reads the call.
  - `staff_left_closes_a_conference_where_only_the_patient_stayed`: both staff leave; at +59 s still open, at +60 s `staff_left`.
- [ ] Step 2: Gate (`video_conference_api`) → FAIL.
- [ ] Step 3: Implement.
- [ ] Step 4: Gate, all four lines → PASS; `cargo fmt --all -- --check`.
- [ ] Step 5: Commit `feat(video): add a participant to a running call; decline and leave rules for conferences`.

### Task 3: My recent calls and the people I can call

The chat's `GET /messages/allowed-peers` hides colleagues the chat does not pair, so the picker gets its own source (spec addendum, «Список людей для вибору»).

**Files:**
- Modify: `crates/server/src/video/calls.rs`, `crates/server/src/audit.rs`, `crates/server/src/messages.rs` (the portal-login branch of `load_allowed_peer_rows` extracted as `pub(crate) load_callable_portal_rows(state, auth, search) ` with no behaviour change; the chat keeps calling it)
- Test: `crates/server/tests/video_conference_api.rs`, unit tests in `calls.rs` and `audit.rs`

**Interfaces — Produces:**
- `GET /api/v1/video-calls/callable?search=` → 200 `{ "people": [CallablePerson] }`; 503 `video_not_configured`; 403 for a portal login or without `video_calls.use`.
  - `CallablePerson`: `{ "id", "name", "role", "is_staff", "shared_patients"?: [{ "id", "name", "patient_id" }] }`; no e-mail.
  - Staff rows: every active non-patient account whose role holds `video_calls.use`, except me.
  - Portal rows: exactly the chat's portal peers of the caller (same query), with `shared_patients`; none for a role without patient chat.
  - `search` filters by name (case-insensitive, trimmed, max 100 chars); at most 50 rows ordered by name.
- `audit::ROUTINE_READ_ROUTE_SUFFIXES` gains `"/video-calls/callable"` (queried while typing).
- `GET /api/v1/video-calls/recent` → 200 `{ "calls": [RecentCall] }`; 503 `video_not_configured`; 403 for a portal login or without `video_calls.use`.
- `RecentCall`: `{ "id", "kind", "created_at", "ended_at": string|null, "outgoing": bool, "outcome": "open"|"answered"|"missed"|"unanswered"|"declined", "duration_seconds": number|null, "people": [{ "user_id", "name", "role", "is_staff" }] }`. `people` = every participant except me, in invitation order.
- **Rows:**
  - the 30 most recent by `created_at DESC, id`;
  - only calls with a `video_call_participants` row of mine;
  - and of those, only calls I created, or that rang (`staff_joined_at IS NOT NULL`), or in which I had a presence row.
- `calls::RecentFacts { open: bool, i_created: bool, rang: bool, i_entered: bool, i_declined: bool, end_reason: Option<EndReason>, people_ever: i64 }` and the pure `calls::recent_outcome(facts: &RecentFacts) -> &'static str`. The first match wins:
  1. `open`;
  2. `declined` (I declined and never entered, or I created it and it ended `declined`);
  3. `missed` (not mine, rang, never entered, not declined);
  4. `unanswered` (mine, `people_ever < 2`);
  5. else `answered`.
- `duration_seconds` (only for `answered`): `max(left_at)` over the call's presence rows minus the first `joined_at` of the second distinct person (the second-smallest per-person first join). Otherwise `null`.
- `audit::ROUTINE_READ_ROUTE_SUFFIXES` gains `"/video-calls/recent"`.

- [ ] Step 1: Failing tests:
  - `recent_lists_only_my_calls_newest_first_up_to_30`: 31 calls of mine give 30, newest first; a call between two others is absent.
  - `recent_words_each_persons_outcome_from_the_facts`. A conference where A calls B, C and D: A and B talk, C never answers, D declines; then a second call of A that nobody answers. Expect:
    - for A: `answered` with `duration_seconds > 0`, `outgoing: true`;
    - for B: `answered`, `outgoing: false`;
    - C: `missed`; D: `declined`;
    - A's second call: `unanswered`, `duration_seconds: null`.
  - `a_call_that_never_rang_is_not_in_the_invitees_list`: created, never joined, closed by the 5-minute rule. The invitee's list is empty; the creator's shows `unanswered`.
  - `a_patient_cannot_read_recent_calls`: 403.
  - `an_erased_patients_calls_leave_the_list`: after `privacy::delete_patient_calls_in_tx` for the patient, the manager's list no longer has that call and still has a colleague call.
  - `callable_lists_every_staff_member_with_the_capability`: IT admin's list contains the interpreter, the concierge and the CEO (none of whom the chat pairs with IT admin, except the CEO), not IT admin itself and not a deactivated colleague.
  - `callable_never_lists_patients_the_caller_may_not_call`: the manager sees the assigned patient's login with `shared_patients`, not an unassigned patient; Billing and IT admin see no portal login at all.
  - `callable_search_filters_by_name`: a name fragment returns only matching rows.
  - `a_patient_cannot_read_callable`: 403.
  - Unit tests: `recent_outcome_follows_the_facts` (one case per branch, including "mine and declined"); `audit.rs` `the_recent_calls_read_is_routine` and `the_callable_read_is_routine`.
- [ ] Step 2: Gate (`video_conference_api`, `--lib video::`, plus `-p gmed-server --lib audit::`) → FAIL.
- [ ] Step 3: Implement.
- [ ] Step 4: Gate, all lines → PASS; `cargo fmt --all -- --check`; clippy.
- [ ] Step 5: Commit `feat(video): my 30 most recent calls and the people I can call`.

### Task 4: Browser core for conferences

**Files:**
- Create: `frontend/src/lib/video-call/api.test.ts`
- Modify: `frontend/src/lib/video-call/api.ts`, `call-store.ts`, `call-store.test.ts`, `texts.ts`, `texts.test.ts`, `view-model.ts`, `view-model.test.ts`, `frontend/src/components/video-call/video-call-test-fixtures.ts`, `frontend/src/pages/chat/page.tsx` (`ChatVideoCallButton`: the one `startCall` call)

**Interfaces — Consumes:** Tasks 1–3 (routes and JSON shapes above).

**Interfaces — Produces:**
- `api.ts`:
  - `VideoCallKind = "direct" | "group" | "appointment"`;
  - `createVideoCall(input: { userIds: string[]; patientId?: string | null }): Promise<VideoCall>` posts `{ user_ids, patient_id }`;
  - `addVideoCallParticipant(callId: string, input: { userId: string; patientId?: string | null }): Promise<VideoCall>`;
  - `type RecentVideoCall` mirroring `RecentCall`, and `fetchRecentVideoCalls(): Promise<RecentVideoCall[]>` (`cache: "no-store"`);
  - `type CallablePerson` mirroring Task 3, and `fetchCallablePeople(search: string): Promise<CallablePerson[]>`;
  - `refusedUserIds(error: unknown): string[]`, reading `body.refused_user_ids` of a 403 `video_call_invitees_not_allowed`, otherwise `[]`.
- `call-store.ts`:
  - `VideoCallApi` gains `addVideoCallParticipant`;
  - `startCall(input: { userIds: string[]; patientId?: string | null }): Promise<void>`;
  - new `addParticipant(input: { userId: string; patientId?: string | null }): Promise<void>`, which rethrows API errors and on success replaces `call` with the answer;
  - the snapshot gains `open: VideoCall[]`: the `/active` list with `state !== "ended"` and `staff_joined_at !== null`. A call nobody of staff entered yet is left out, so «Присоединиться» never becomes the first staff join that rings everybody in the joiner's name.
  - **Ring rule:** `incoming` and the 45 s window key on *my* participant state `invited` (plus `staff_joined_at !== null`, not the initiator, not handled or claimed elsewhere), not on `call.state === "ringing"`. `firstSeen` is set when a call first shows me `invited` after a staff join.
- `texts.ts`:
  - `VideoCallTexts.participant_declined`: ru «Отклонено», de «Abgelehnt», en «Declined», es «Rechazado».
  - New `interface VideoCallStaffTexts` and `videoCallStaffTexts(lang: "ru" | "de"): VideoCallStaffTexts`, staff only, no portal languages. Keys and values (ru | de):

    | key | ru | de |
    |---|---|---|
    | new_call | Новый звонок | Neuer Anruf |
    | call_people | Позвонить | Anrufen |
    | search | Поиск | Suche |
    | patient | Пациент | Patient |
    | not_allowed | Нельзя позвонить | Anruf nicht möglich |
    | one_patient_only | В звонке может быть только один пациент | Im Anruf kann nur ein Patient sein |
    | running_now | Сейчас идёт | Läuft gerade |
    | in_call | Вы в звонке | Sie sind im Anruf |
    | join | Присоединиться | Beitreten |
    | recent | Последние звонки | Letzte Anrufe |
    | no_calls | Звонков пока нет | Noch keine Anrufe |
    | outgoing / incoming | Исходящий / Входящий | Ausgehend / Eingehend |
    | outcome_open | Идёт | Läuft |
    | outcome_missed | Пропущен | Verpasst |
    | outcome_unanswered | Без ответа | Nicht angenommen |
    | outcome_declined | Отклонён | Abgelehnt |
    | add_participant | Добавить участника | Teilnehmer hinzufügen |
    | add | Добавить | Hinzufügen |

- `api.ts` `VideoCallParticipant` gains `invited_by: string | null`.
- `view-model.ts`:
  - `callerOf(call: VideoCall, meId: string | null)`: the participant who invited me (`invited_by` of my row), falling back to the initiator. The incoming card therefore names the adder for an added person.
  - `absentParticipants(call: VideoCall, meId: string | null): { userId: string; name: string; state: "invited" | "declined" }[]` (the others who are invited or declined, in order);
  - `canAddParticipant(snapshot: VideoCallSnapshot, meId: string | null, isStaff: boolean): boolean` (staff, `phase === "connected"`, my state `present`, fewer than 6 participants without `declined`).

- [ ] Step 1: Failing tests:
  - `call-store.test.ts`:
    - `a_conference_invitee_rings_after_two_others_answered` (call `active`, my state `invited`, so it is in `incoming`; gone after 45 s);
    - `an_added_participant_rings_in_a_running_call`;
    - `start_call_sends_every_invitee` (the fake API receives `userIds` and `patientId`);
    - `the_chat_call_still_starts_with_one_invitee`;
    - `add_participant_rethrows_the_refusal` (snapshot unchanged);
    - `add_participant_shows_the_new_person_at_once`;
    - `open_calls_are_in_the_snapshot` (and `a_call_no_staff_member_entered_is_not_in_open`);
    - all existing store tests pass unchanged apart from the `startCall` argument.
  - `api.test.ts`: `refused_user_ids_are_read_from_the_refusal` (and `[]` for any other error).
  - `texts.test.ts`: `every_language_has_every_key_and_none_is_empty` (existing, now covering `participant_declined`); `staff_texts_exist_in_ru_and_de_and_none_is_empty`.
  - `view-model.test.ts`:
    - `absent_people_are_named_with_their_state`;
    - `an_added_person_is_called_by_the_adder` (`callerOf`);
    - `only_present_staff_may_add_and_only_below_six`;
    - `a_conference_label_is_the_first_present_person_and_the_count` (existing `otherPartyLabel` with 4 people gives `"<name> +3"`).
- [ ] Step 2: `node node_modules/vitest/vitest.mjs run src/lib/video-call` → FAIL.
- [ ] Step 3: Implement. In the same task change the chat button's one call to `startCall({ userIds: [peerId], patientId: patientId ?? null })` so `typecheck` stays green; its 422 `patient_context_required` handling is unchanged.
- [ ] Step 4: → PASS; `node node_modules/typescript7/bin/tsc -b`; eslint on the changed files.
- [ ] Step 5: Commit `feat(video): browser store rings each invitee by their own state; several invitees, add participant`.

### Task 5: The «Видеозвонки» page, menu item and «Новый звонок»

**Files:**
- Create:
  - `frontend/src/pages/video-calls/index.ts`, `page.tsx`, `page.test.tsx`, `new-call-dialog.tsx`, `model.ts`, `model.test.ts`;
  - `frontend/src/components/video-call/video-call-people-picker.tsx`, `video-call-people-picker.test.tsx`.
- Modify:
  - `frontend/src/App.tsx` (lazy `VideoCallsPage`, `<Route path="video-calls" …>` next to `chat`);
  - `frontend/src/lib/staff-route-access.ts`, `frontend/src/lib/staff-route-access.test.ts`;
  - `frontend/src/components/nav-panel.tsx`, `frontend/src/components/command-palette.tsx`;
  - `frontend/src/lib/i18n/index.ts`, `ru.ts`, `de.ts`.

**Interfaces — Consumes:** Task 4 (`fetchCallablePeople(search)`, `CallablePerson`). The chat's `fetchAllowedPeers` is not used: it hides colleagues the chat does not pair.

**Interfaces — Produces:**
- **Route rule** in `STAFF_ROUTE_RULES`, placed directly after `chat`:
  `{ id: "video-calls", match: "exact", path: "/video-calls", roles: ROLES_CHAT, capability: "video_calls.use", nav: { section: "main", labelKey: "nav_video_calls", after: "chat", requires: "videoCallsEnabled" } }`.
  - `StaffNavContext` gains `videoCallsEnabled?: boolean`.
  - `nav-panel.tsx` and `command-palette.tsx` pass `videoCallsEnabled: Boolean(user.video_calls_enabled) && !isNativeRuntime()`.
  - i18n `nav_video_calls`: ru «Видеозвонки», de «Videoanrufe».
- `model.ts`:
  - `type PickedPerson = { userId: string; isPortal: boolean; patientId: string | null }`;
  - `canPick(selected: PickedPerson[], candidate: CallablePerson, mode: "many" | "one"): boolean` (at most 5 in `many`, 1 in `one`; never a second portal login);
  - `formatCallLength(seconds: number): string` (`m:ss` under an hour, else `h:mm:ss`);
  - `outcomeWord(call: RecentVideoCall, texts: VideoCallStaffTexts): string | null` (`null` for `answered`, which shows the length instead).
- **`VideoCallPeoplePickerView`** (presentational, all state in props, so `renderToStaticMarkup` tests can set it):
  - props `{ mode: "many" | "one"; texts: VideoCallStaffTexts; lang: "ru" | "de"; people: CallablePerson[]; selected: PickedPerson[]; refused: string[]; patientRequired: boolean; search: string; submitLabel: string; busy: boolean; onSearch(value: string): void; onToggle(person: CallablePerson): void; onPatient(userId: string, patientId: string): void; onSubmit(): void }`;
  - search box (label «Поиск»);
  - each person a row with a checkbox, the name and the role word (`formatRoleLabel`). A row that `canPick` refuses is disabled unless it is already ticked;
  - a ticked portal login with more than one `shared_patients` gets a «Пациент» select, marked invalid while `patientRequired`;
  - a refused row shows «Нельзя позвонить» in words;
  - the submit button is filled (default variant) and disabled without a choice or while `busy`.
- **`VideoCallPeoplePicker`**: the stateful wrapper.
  - props `{ mode; texts; lang; excludeUserIds: string[]; refused: string[]; patientRequired: boolean; submitLabel; busy; onSubmit(selection: { userIds: string[]; patientId: string | null }): void }`;
  - it holds `search` and `selected`, and calls `fetchCallablePeople(search)` 250 ms after typing stops, dropping `excludeUserIds`.
- **`NewCallDialog`**: title «Новый звонок», the picker in `many` mode, `submitLabel` «Позвонить».
  - On submit it calls `actions.startCall({ userIds, patientId })` and closes; the pre-join opens.
  - **403 `video_call_invitees_not_allowed`:** the dialog stays open with `refused = refusedUserIds(error)`.
  - **423 (restricted record):** the dialog stays open with `refused` = the one ticked portal login.
  - **422 `video_call_one_patient_only`:** shows «В звонке может быть только один пациент».
  - **422 `patient_context_required`:** sets `patientRequired`.
  - **Anything else:** the toast `connect_failed`.
- **`VideoCallsPageView`** (presentational, props: snapshot, `recent: RecentVideoCall[] | null`, texts, staff texts, `meId`, handlers) and **`VideoCallsPage`** (wiring).
  - Header «Видеозвонки» and the filled button «Новый звонок» (disabled while `phase !== "idle"`).
  - Section «Сейчас идёт», one row per `snapshot.open` call: `otherPartyLabel`, then «Вы в звонке» plus «Развернуть» for this tab's connected call, else «Присоединиться» (`openPrejoin(id)`, disabled while `phase !== "idle"`). The section is hidden when empty.
  - Section «Последние звонки»: one row per call with the names (comma-separated), date and time via `formatAppDate`/`formatAppTime`, «Исходящий»/«Входящий», and the length in the mono face or the outcome word. «Звонков пока нет» when empty.
  - **Refetch:** `fetchRecentVideoCalls()` runs on mount and whenever `snapshot.open.length` decreases.
  - **Video off:** `model.ts` `videoCallsPageMode(enabled: boolean): "page" | "redirect"`. When `useVideoCall().enabled` is false it is `"redirect"` and `VideoCallsPage` renders `<Navigate to="/" replace />`.

- [ ] Step 1: Failing tests:
  - `staff-route-access.test.ts`:
    - `the_video_calls_route_follows_video_calls_use`: open for every `ROLES_CHAT` role; closed for `patient` and for a capability list without `video_calls.use`.
    - `the_video_calls_menu_item_needs_video_calls_enabled`: absent without the context flag; with it, present right after `chat` and before `notes`.
  - `model.test.ts`: `no_more_than_five_people_and_one_portal_login_can_be_picked`, `call_lengths_are_formatted` (`59 → "0:59"`, `754 → "12:34"`, `3725 → "1:02:05"`), `each_outcome_but_answered_has_a_word`, `without_video_the_page_redirects_home` (`videoCallsPageMode(false) === "redirect"`).
  - `video-call-people-picker.test.tsx` (`renderToStaticMarkup` of `VideoCallPeoplePickerView` with fixed `people` and `selected`):
    - `a_portal_login_with_two_patients_asks_which_patient`;
    - `a_refused_person_is_marked_in_words`;
    - `the_sixth_person_cannot_be_ticked` (5 selected: the other rows are disabled);
    - `a_second_portal_login_cannot_be_ticked`;
    - `the_call_button_is_filled_and_disabled_without_a_choice`.
  - `page.test.tsx` (`VideoCallsPageView`):
    - `the_page_offers_new_call_and_lists_running_and_recent_calls`;
    - `a_running_call_of_this_tab_offers_expand_not_join`;
    - `recent_rows_show_length_or_outcome_in_words`.
- [ ] Step 2: `node node_modules/vitest/vitest.mjs run src/pages/video-calls src/components/video-call/video-call-people-picker.test.tsx src/lib/staff-route-access.test.ts` → FAIL.
- [ ] Step 3: Implement with `frontend/src/components/ui/` (`Button`, `Dialog`, `Input`, `SelectField`) and `PageHeader` from `@/components/ui-shell`, per `docs/design-system/gmed-interface.md`. Plain 1px borders, no coloured stripes.
- [ ] Step 4: → PASS; also `src/lib/role-cabinets.test.ts src/lib/shell-qa-2026-11-12.test.ts`; `node node_modules/typescript7/bin/tsc -b`; eslint on the changed files; `node scripts/check-staff-spa-navigation.mjs`.
- [ ] Step 5: Commit `feat(video): «Видеозвонки» page with new call, running call and recent calls`.

### Task 6: «Добавить участника» in the call and the conference view

**Files:**
- Create: `frontend/src/components/video-call/video-call-add-participant.tsx`
- Modify: `frontend/src/components/video-call/video-call-overlay.tsx`, `video-call-overlay.test.tsx`, `video-call-provider.tsx`, `frontend/src/lib/video-call/view-model.ts` (`CallScreen`), `video-call-test-fixtures.ts`

**Interfaces — Consumes:** Task 4 (`addParticipant`, `absentParticipants`, `canAddParticipant`, `refusedUserIds`, `VideoCallStaffTexts`), Task 5 (`VideoCallPeoplePicker`).

**Interfaces — Produces:**
- `CallScreen.staffTexts: VideoCallStaffTexts | null`: set by `useCallScreen` in the console (`videoCallStaffTexts(lang === "ru" ? "ru" : "de")`), `null` in the portal.
- Overlay:
  - **People line:** under the title, one entry per `absentParticipants`: «{name} · Вызов…» (existing `calling`) for `invited`, and «{name} · Отклонено» (`participant_declined`) for `declined`.
  - **«Добавить участника»** control (filled, `UserPlus` icon with the label) when `staffTexts` is set and `canAddParticipant(...)`. It opens `VideoCallAddParticipant`: a `Dialog` with the picker in `one` mode, `excludeUserIds` = the call's participants, `submitLabel` «Добавить». Submit runs `actions.addParticipant(...)` and closes on success.
  - **Refusal:**
    - 403 keeps the dialog open with `refused = refusedUserIds(error)`, and 423 with `refused` = the picked person; 422 `patient_context_required` sets `patientRequired`; 422 `video_call_one_patient_only` shows its text.
    - 409 `video_call_full` shows the existing `call_full` text; 409 `video_call_ended` closes the dialog.
- The header panel and the mini window keep `otherPartyLabel` («<name> +N»); no change.

- [ ] Step 1: Failing tests in `video-call-overlay.test.tsx`:
  - `the_overlay_offers_add_participant_to_present_staff_only`: present staff yes; portal (`staffTexts: null`) no; staff still in pre-join no.
  - `add_participant_is_gone_at_six_people`.
  - `the_overlay_names_invited_and_declined_people_in_words`.
  - `six_people_fit_the_tile_grid`: six tiles render; the grid classes include `lg:grid-cols-3`.
- [ ] Step 2: `node node_modules/vitest/vitest.mjs run src/components/video-call` → FAIL.
- [ ] Step 3: Implement.
- [ ] Step 4: → PASS (all files in `src/components/video-call`, `src/lib/video-call`); `node node_modules/typescript7/bin/tsc -b`; eslint on the changed files.
- [ ] Step 5: Commit `feat(video): add a participant from the expanded call; invited and declined people in words`.

### Task 7: Three-browser run on the local stack, documentation

**Files:**
- Modify: `frontend/tests/e2e-live/video-call.spec.ts` (a new `test(...)` beside the existing one; shared helpers stay)
- Modify (WSL, not in the repository): `~/gmed-video-stack/stack.sh` (`seed`), `~/gmed-video-stack/README.txt`
- Modify: `docs/architecture/video-calls_ua.md`, `docs/backlog/02_rbac-matrix_ua.md` (the `video_calls.use` sentence), `docs/00_source-of-truth_ua.md` (row dated 2026-12-14 in «Зафіксовані зміни scope»)

- [ ] Step 1: Stack.
  1. Read `~/gmed-video-stack/README.txt` (`MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu-24.04 -- cat /home/oleks/gmed-video-stack/README.txt | tr -d '\0'`).
  2. Rebuild the backend: `build-locked.sh`, then `stack.sh backend`.
  3. Start Vite on 4191.
  4. **Before running anything**, confirm that Vite proxies `/api` to the local backend `127.0.0.1:3391`, not DEV. The run writes data.
  5. In `stack.sh seed`, export `VIDEO_INTERPRETER_EMAIL` and `VIDEO_INTERPRETER_USER_ID` from `seed.json` (`credentials.interpreter`). If `stack.sh sql` shows no active `patient_assignments` row for the seed's interpreter and patient, the seed adds one with `stack.sh sqlw`, copying the column set of the manager's own row: local stack only, synthetic.
- [ ] Step 2: New test `a manager starts a conference from the menu and adds the interpreter to a chat call`, three contexts (manager, interpreter, patient) with the fake media flags of the existing spec.
  - **Part A, conference from the menu.** The manager opens `/video-calls` → «Новый звонок» → ticks the patient and the interpreter (search by name) → «Позвонить» → «Войти в звонок».
    - Interpreter and patient each answer their incoming card.
    - In each of the three contexts the overlay has two remote `<video>` elements with `videoWidth > 0` and moving frames.
    - The interpreter presses «Выйти»; manager and patient still play each other.
    - The manager presses «Завершить для всех»; all three return to idle and `/video-calls/active` is empty.
    - The manager's «Последние звонки» shows the call with a length, «Исходящий».
  - **Part B, add to a chat call.** The manager starts «Видеозвонок» from the chat with the patient; both connect.
    - The manager expands the call, presses «Добавить участника», picks the interpreter, presses «Добавить».
    - The interpreter's incoming card appears while the call is `active`; the interpreter answers; three tiles in every context.
    - The manager leaves: interpreter and patient go on (staff is still present).
    - The interpreter presses «Завершить для всех».
- [ ] Step 3: Run `bash //wsl.localhost/Ubuntu-24.04/home/oleks/gmed-video-stack/run-spec.sh "C:/Users/oleks/AppData/Local/Temp/claude/s/326130923347/scratchpad/pw-video-conf"` → PASS. Screenshots of the page and of the expanded three-person call go to `VIDEO_SHOTS_DIR` for the owner. Run only this spec: no full e2e.
- [ ] Step 4: Documentation (Ukrainian).
  - `video-calls_ua.md`:
    - «Що це і хто кому може подзвонити»: conferences, the one access rule, one patient per call.
    - «Частини системи»: new routes `POST /video-calls/{id}/participants`, `GET /video-calls/recent` and `GET /video-calls/callable`, the page `/video-calls`; colleagues call any colleague (owner's decision), patients only by the chat rule.
    - «Життя дзвінка»: decline in a conference, close on the last leave, «Добавить участника».
    - «Ліміти»: 5 invitees at create, 6 non-declined at add.
    - «Що буде далі»: renumbered as in the spec.
    - New section «Проба 3 (локально, конференція)» with what Part A and Part B proved and what was not checked.
  - RBAC matrix: one sentence that the menu item «Видеозвонки» (`/video-calls`) follows `video_calls.use`, and that staff ↔ staff calls need only `video_calls.use` on both sides (no chat role pairs) while calls with a patient follow the chat's patient rule; no new capability.
  - `00_source-of-truth_ua.md`: a 2026-12-14 row: the owner's change (menu, conferences up to 6 people, add participant, recent calls), link to the architecture note.
  - Check the links.
- [ ] Step 5: Commit `feat(video): three-browser conference run; docs for the calls menu and conferences` (spec and docs only; the WSL stack files are not in the repository).
