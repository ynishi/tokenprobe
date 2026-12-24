//! The rules and types of the problem, in its own words.
//!
//! Pure: nothing here touches the file system, a process, the environment, the
//! network, the clock or a random source. A value that comes from outside
//! (a file's contents, the current time, an observation's id) is passed in by
//! the caller.
//! A value with rules is a type, not a `String`: an enum for a closed set,
//! a newtype that checks its input for anything else.
//!
//! The model, from the smallest value to the report:
//!
//! ```text
//! nonempty ids time measured tokens cost attributes hex values with rules
//!    |                \
//!    +-- compare       \          the result of comparing two values of one
//!    |                  \         kind: the same, or the fields that differ
//!    `-- commit          \        git's facts: hashes, a short hash and its
//!          |              \       resolution, an entry of a journal of HEAD
//!          `-- journal     \      the position in each journal of HEAD before a
//!                           \     call, and what each says after it
//!                   observation   Fact (what one path said), Observation (a
//!                      |          received fact with its id), ObservationKey,
//!                      |          RunRef (a place in a session), Run (a
//!                      |          session and a place: one run), SeenPlace
//!                      |          (the place an agent id tells), SeenRun (a
//!                      |          hook's run)
//!                 kind  |          what the event of a call says the call was for
//!                     call          Calls: observations joined by request id
//!                       |
//!                   reconcile          agreement between the two paths
//! commit journal observation ids time nonempty call reconcile
//!    `-- link                      what a commit sighting claims and the evidence
//!                                  it rests on; whether two sightings or two
//!                                  marks are the same; links and replacements;
//!                                  how many sightings and journals were not
//!                                  read, and how many printed short hashes name
//!                                  no commit
//! link
//!    `-- link_account               what `links` lists: the links of the whole
//!                                  ledger, the range of a session chosen from
//!                                  them, and where each commit's replacements
//!                                  lead
//! ids time call
//!    `-- label                     the words a user gives sessions, one chain each
//! ids time
//!    `-- chart                     the chart of accounts: a tree of accounts,
//!                                  its versions in one chain, and what a label
//!                                  that names an account is read as
//! call kind label chart
//!    `-- classify                  rules of classification, and each call's account
//!                                  (a place not observed beside them)
//! classify place
//!    `-- sorted                    the calls as they were sorted, one entry each
//! ids
//!  `-- uncounted                   what could not be counted: the unreadable
//!                                  records by session, and the damaged files
//! ids time compare call
//!  `-- prompt                      a prompt named by its session and its prompt
//!                                  id, the submission the hook keeps of it, and
//!                                  the prompts submitted that no call answered
//! ids time compare call prompt label
//!  `-- work                        a piece of work, the marks that start,
//!                                  continue and stop one in a scope, the stamp a
//!                                  prompt takes when it is submitted, and the
//!                                  place of each call on the axis of work
//! ids observation link
//!  `-- tie                         the records of a tool call (the hook's tie,
//!                                  the transcript's tool use) and of the start
//!                                  of a subagent's run, by their keys
//! ids tie
//!  `-- instruction                 the instruction a call of a subagent's run
//!                                  answers, read by the transcript import
//! ids time prompt work
//!  `-- placement                   the work placements received afterwards, one
//!                                  chain per prompt or call, their senders'
//!                                  keys, and the declarations of work
//! place work link
//!  `-- commit_places               each linked commit placed in the piece of
//!                                  work of the tool calls that made it, and each
//!                                  commit placed with no link
//! ```
//!
//! Each judgement has one place that makes it: whether two facts are the same
//! ([`observation::Fact::compare`]), the shape and order of a difference of two
//! values of one kind ([`compare::Comparison::of`]), whether two token counts
//! are the same ([`tokens::TokenCounts::diff`]), which observations are one
//! call and what the call rests on
//! ([`call::Calls::from_evidence`]), whether the record
//! carries a call of a kind ([`kind::EventKind::is_outside_record`]), which way
//! a finding points ([`call::FindingKind::bearing`]), where a call stands
//! between the paths ([`call::Call::standing`]), what a range answers
//! ([`reconcile::Reconciliation::verdict`]) and the
//! reconciliation ([`reconcile::Reconciliation::of`]), what a short hash
//! resolves to ([`commit::HashLookup::resolve`]), what each journal of HEAD
//! says after a call ([`journal::HeadMarks::since`]), whether marks were taken
//! in the repository asked after ([`journal::HeadMarks::taken_in`]), whether a
//! text is the id of a journal ([`journal::JournalId::from_hex`]), the entries
//! added with their places ([`journal::JournalSpans::added`]), what each journal
//! said for the call ([`journal::JournalSpans::readings`]), what a commit
//! sighting claims ([`link::sighting::SightingContent::claims`]), whether a
//! sighting read the journals ([`link::sighting::SightingContent::journals`]),
//! whether a sighting is worth keeping
//! ([`link::sighting::SightingContent::keeping`]), whether evidence is a record
//! ([`link::evidence::Evidence::strength`]), whether two sightings are
//! the same ([`link::sighting::SightingContent::compare`]), what identifies a
//! sighting ([`link::sighting::SightingContent::identity`]), whether two marks
//! are the same ([`link::sighting::HeadMark::compare`]), whether an agent id
//! makes the main run or an agent's ([`observation::SeenPlace::from_agent`]),
//! which run of a ledger a hook's run is ([`observation::SeenRun::match_in`]),
//! how many sightings and journals were not read
//! ([`link::links::Readings::of`]), how many short hashes name no commit, by
//! reason ([`link::links::ShortCounts::of`]), which commits are linked (the
//! entrance from outside the domain is [`link_account::LinkAccount::of`]),
//! whether a correction is accepted
//! ([`link::correction::AdmittedCorrection::of`]), whether the corrections of a
//! commit are one chain ([`link::correction::Corrections::new`]), which commits
//! are claimed and by which runs ([`link::links::ClaimIndex::of`]), what a
//! commit is decided to be after its corrections
//! ([`link::correction::Settled`]) and where replacements lead
//! ([`link::replacement::Replacements::follow`]), whether the labels of a session
//! are one chain ([`label::Labels::new`]), whether a version of a chart of
//! accounts is accepted ([`chart::Chart::revised`]) and what a label that names
//! an account is read as ([`chart::Chart::read`]), whether a label is accepted
//! ([`label::AdmittedLabel::of`]), and which account a call is given
//! ([`classify::ClassRules::classify`]), whether a condition holds of a call, fails
//! or rests on what no event observed ([`classify::Condition::holds`]), what a
//! call's purpose is ([`classify::Purpose::of`]), which rows fit the chart they name
//! ([`classify::ClassRules::of`]), which names an account cannot have
//! ([`chart::NotAnAccount`]), what a settled commit
//! comes to and what made its link ([`link::correction::Settled::settles`]),
//! whether two submissions of one prompt are the same
//! ([`prompt::PromptSubmission::compare`]), why a call is outside every prompt
//! ([`prompt::OutsidePrompt::of`]), which prompts had no call
//! ([`prompt::SeenWithoutCalls::of`]), whether a work mark is accepted
//! ([`work::CheckedMark::of`]), which work a scope has open
//! ([`work::WorkMarks::open`]), what a prompt is stamped with
//! ([`work::Stamped::decide`]), the place of each call on the axis of work
//! ([`place::PlaceFacts::place_of`]), whether the work placements of a subject are
//! one chain ([`placement::Placements::new`]) and which placement holds for it
//! ([`placement::Placements::current`]), where a placement may put a subject
//! ([`placement::DeclaredWork::placeable`]), which tool calls made a linked
//! commit ([`link::links::Makers::of`]), where a linked commit stands on the
//! axis of work ([`place::PlaceFacts::place_of_linked_commit`]), and which
//! commits are placed with no link ([`commit_places::CommitPlaces::of`]).
//! Nothing here adds tokens or costs of calls up (REQ-56).
//!
//! Types here carry no serialisation: the shape a value is stored or sent in
//! belongs to the edge, which maps to and from these types.

pub mod attributes;
pub mod call;
pub mod chart;
pub mod classify;
pub mod commit;
pub mod commit_places;
pub mod compare;
pub mod cost;
pub mod hex;
pub mod ids;
pub mod instruction;
pub mod journal;
pub mod kind;
pub mod label;
pub mod link;
pub mod link_account;
pub mod measured;
pub mod nonempty;
pub mod observation;
pub mod place;
pub mod placement;
pub mod prompt;
pub mod reconcile;
pub mod sorted;
pub mod tie;
pub mod time;
pub mod tokens;
pub mod uncounted;
pub mod work;
