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
//!                    /  |  \
//!               totals  |   reconcile  Figures with what they rest on, per Run;
//!                  |    |              agreement between the two paths
//!                  `--- price          a price table, and the cost it computes
//!                                      for a call
//! commit journal observation ids time nonempty call reconcile
//!    `-- link                      what a commit sighting claims and the evidence
//!                                  it rests on; whether two sightings or two
//!                                  marks are the same; links, shares and
//!                                  replacements; how many sightings and journals
//!                                  were not read, and how many printed short
//!                                  hashes name no commit
//! link totals price
//!    `-- link_account               what `links` reports: the links of the whole
//!                                  ledger, the range of a session chosen from
//!                                  them, where each commit's replacements lead, and
//!                                  the calls split by whether their run has a link
//! ids time call
//!    `-- label                     the words a user gives sessions, one chain each
//! call kind totals price label
//!    `-- classify                  rules of classification, each call's kind and
//!                                  share (a place not observed beside them), the
//!                                  one map of the places, the calls split by
//!                                  each, and the kind of each run
//! classify outcome
//!    `-- classed                   the calls of an outcome account's range
//!                                  sorted, and the states of commits by the kind
//!                                  of their run
//! classify classed outcome
//!    `-- sorted                    the calls as they were sorted, one entry each,
//!                                  read from the same map the totals are made from
//! outcome reconcile cost uncounted
//!    `-- measure                   whether the figures of a range can be
//!                                  trusted, judged first, and the yield as a set
//! ids
//!  `-- uncounted                   what could not be counted: the unreadable
//!                                  records by session, and the damaged files
//! ids time compare call
//!  `-- prompt                      a prompt named by its session and its prompt
//!                                  id, the submission the hook keeps of it, and
//!                                  the place of each call of a range on the axis
//!                                  of prompts, beside the prompts submitted that
//!                                  no call answered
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
//! outcome place work link
//!  `-- work_outcome                each linked commit placed in the piece of
//!                                  work of the tool calls that made it, and what
//!                                  came of each piece of work under the unit
//!                                  `work`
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
//! ([`reconcile::Reconciliation::verdict`]), what a call costs by a table
//! ([`price::PriceTable::price`]), the totals ([`totals::Totals::of`]) and the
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
//! ([`link::correction::Settled`]), whether evidence counts
//! ([`link::links::EvidencePolicy::admit`]), the share linked
//! ([`link::share::LinkShare::of`]) and where replacements lead
//! ([`link::replacement::Replacements::follow`]), the sums of calls put in parts
//! by run ([`totals::Totals::split`]) and call by call
//! ([`totals::Totals::split_calls`]), whether the labels of a session are one
//! chain ([`label::Labels::new`]), whether a label is accepted
//! ([`label::AdmittedLabel::of`]), and which kind and share a call has
//! ([`classify::ClassRules::classify`]), whether a condition holds of a call, fails
//! or rests on what no event observed ([`classify::Condition::holds`]), what a
//! call's purpose is ([`classify::Purpose::of`]), the place and the kind of the
//! run of each call of a range (`classify::Classified::of`), whether a run
//! with no link was observed ([`link_account::LinkAccount::of`]), and whether
//! the figures of a range can
//! be trusted ([`measure::TrustChecks::judge`]), and which of the records that
//! could not be read count against a range
//! ([`uncounted::UnreadableCounts::against`]), whether a place on the axis of
//! kinds is a kind ([`classify::KindSlot::place`], [`classify::RunKind::place`],
//! [`classed::UnitKind::place`]), which names a kind cannot have
//! ([`classify::ClassRules::new`], [`classify::NotAKind`]), what a settled commit
//! comes to and what made its link ([`link::correction::Settled::settles`]),
//! whether two submissions of one prompt are the same
//! ([`prompt::PromptSubmission::compare`]), why a call is outside every prompt
//! ([`prompt::OutsidePrompt::of`]), the place of each call of a range on the axis
//! of prompts and which submissions are in the range ([`prompt::Prompts::of`]),
//! the sums of those calls put in parts by prompt, the one way to split by
//! prompt ([`prompt::Prompts::split`]), whether a work mark is accepted
//! ([`work::CheckedMark::of`]), which work a scope has open
//! ([`work::WorkMarks::open`]), what a prompt is stamped with
//! ([`work::Stamped::decide`]), the place of each call on the axis of work
//! ([`work::WorkPlaces::of`]), whether the work placements of a subject are
//! one chain ([`placement::Placements::new`]) and which placement holds for it
//! ([`placement::Placements::current`]), where a placement may put a subject
//! ([`placement::DeclaredWork::placeable`]), which tool calls made a linked
//! commit ([`link::links::Makers::of`]), where a linked commit stands on the
//! axis of work ([`place::PlaceFacts::place_of_linked_commit`]), which commits
//! are placed with no link ([`work_outcome::PlacedOnly::of`]), what came of a piece
//! of work ([`work_outcome::WorkOutcomes`], made by the core's own
//! `WorkOutcomes::of`), and which kind of evidence a
//! row asks after ([`outcome::Condition::kind`]). The totals and the
//! reconciliation only count what a call carries; they never compare tokens, and
//! the totals add what the table made of each call without pricing it again.
//!
//! Types here carry no serialisation: the shape a value is stored or sent in
//! belongs to the edge, which maps to and from these types.

pub mod attributes;
pub mod call;
pub mod classed;
pub mod classify;
pub mod commit;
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
pub mod measure;
pub mod measured;
pub mod nonempty;
pub mod observation;
pub mod outcome;
pub mod place;
pub mod placement;
pub mod price;
pub mod prompt;
pub mod reconcile;
pub mod sorted;
pub mod tie;
pub mod time;
pub mod tokens;
pub mod totals;
pub mod uncounted;
pub mod work;
pub mod work_outcome;
