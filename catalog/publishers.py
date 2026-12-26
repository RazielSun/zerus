"""Replay publisher decisions. Approval evidence comes from the trusted caller."""

from dataclasses import dataclass, replace
import re


# The only pre-registry namespace. Its first release is already in main.
_BOOTSTRAP = {
    "action": "bootstrap",
    "namespace": "kiln",
    "owner": "ufna",
    "ownerId": 271578,
    "source": "243afbd61f78711f283f1f4997f46d0693edbe40",
}
_FIELDS = {"action", "namespace", "actor", "subject", "subjectId", "reviewers", "evidence", "reason"}


def _handle(value, *, stored=False):
    if (not isinstance(value, str) or not 1 <= len(value) <= 39
            or not re.fullmatch(r"[a-zA-Z0-9](?:-?[a-zA-Z0-9])*", value)
            or (stored and value != value.lower())):
        raise ValueError("expected a GitHub handle, lowercase in the registry")
    return value.lower()


@dataclass(frozen=True)
class Publisher:
    owner: str
    owner_id: int
    maintainers: frozenset = frozenset()
    status: str = "active"

    @property
    def members(self):
        return frozenset(handle for handle, _ in self.maintainers)

    @property
    def accounts(self):
        return {self.owner: self.owner_id, **dict(self.maintainers)}

    def can_publish(self, actor):
        """Check the role. The caller must also verify accounts[actor] on GitHub."""
        try:
            handle = _handle(actor)
        except ValueError:
            return False
        return self.status == "active" and (handle == self.owner or handle in self.members)


def _decision(event, publishers):
    if not isinstance(event, dict) or set(event) != _FIELDS:
        raise ValueError("unexpected publisher decision fields")
    name = event["namespace"]
    if (not isinstance(name, str) or not re.fullmatch(r"[a-z][a-z0-9-]{0,39}", name)
            or name.endswith("-") or name in {"review", "studio", "zerus"}):
        raise ValueError("invalid or reserved namespace")
    evidence, reason = event["evidence"], event["reason"]
    if not isinstance(evidence, str) or not re.fullmatch(r"(?:issue|pr):[1-9][0-9]{0,9}", evidence):
        raise ValueError("link the ownership, contact or decision evidence in this repository")
    if (not isinstance(reason, str) or not 1 <= len(reason) <= 512
            or reason != reason.strip() or not reason.isprintable()
            or any(c in reason for c in "<>")):
        raise ValueError("record a short, single-line reason")

    action = event["action"]
    actor = _handle(event["actor"], stored=True)
    subject = _handle(event["subject"], stored=True)
    subject_id = event["subjectId"]
    if type(subject_id) is not int or not 1 <= subject_id < 2**53:
        raise ValueError("expected a positive, exact GitHub account ID")
    current = publishers.get(name)
    conflicts = {actor, subject}
    if current:
        accounts = current.accounts
        if subject in accounts:
            if accounts[subject] != subject_id:
                raise ValueError("subject account has changed")
        elif subject_id in accounts.values():
            raise ValueError("account already holds a role under another handle")
        conflicts.update(accounts)
    reviewers = event["reviewers"]
    contested = action == "freeze" and current and actor != current.owner
    minimum = 2 if action == "transfer" or contested else 1
    if not isinstance(reviewers, list) or not minimum <= len(reviewers) <= 16:
        raise ValueError(f"expected {minimum} to 16 independent reviewers")
    handles = {_handle(r, stored=True) for r in reviewers}
    if reviewers != sorted(handles) or conflicts & handles:
        raise ValueError("reviewers must be sorted, distinct and independent")

    if action == "register":
        if current or actor != subject:
            raise ValueError("only a new owner may claim an unallocated namespace")
        publishers[name] = Publisher(subject, subject_id)
        return
    if not current or current.status == "retired":
        raise ValueError("unknown or permanently retired namespace")
    if actor != current.owner and not contested and not (action == "revoke" and actor == subject):
        raise ValueError("only the current owner can request this change")
    if action == "grant" and current.status == "active" and not current.can_publish(subject):
        new = replace(current, maintainers=current.maintainers | {(subject, subject_id)})
    elif action == "revoke" and subject in current.members:
        new = replace(current, maintainers=current.maintainers - {(subject, subject_id)})
    elif action == "transfer" and subject != current.owner:
        # A successor must re-authorize all maintainers. A freeze survives transfer.
        new = Publisher(subject, subject_id, status=current.status)
    elif action == "freeze" and subject == current.owner and current.status == "active":
        new = replace(current, status="frozen")
    elif action == "reinstate" and subject == current.owner and current.status == "frozen":
        new = replace(current, status="active")
    elif action == "retire" and subject == current.owner and current.status == "active":
        new = Publisher(current.owner, current.owner_id, status="retired")
    else:
        raise ValueError("invalid publisher action, subject or lifecycle transition")
    publishers[name] = new


def load(document):
    """Validate a bounded, duplicate-free JSON document and replay its journal."""
    if (not isinstance(document, dict) or set(document) != {"schema", "events"}
            or type(document["schema"]) is not int or document["schema"] != 1):
        raise ValueError("expected publisher registry schema 1")
    events = document["events"]
    if (not isinstance(events, list) or not events or events[0] != _BOOTSTRAP
            or type(events[0]["ownerId"]) is not int):
        raise ValueError("missing or changed publisher bootstrap")
    publishers = {_BOOTSTRAP["namespace"]: Publisher(_BOOTSTRAP["owner"], _BOOTSTRAP["ownerId"])}
    for index, event in enumerate(events[1:], 1):
        try:
            _decision(event, publishers)
        except ValueError as exc:
            raise ValueError(f"publisher event {index}: {exc}") from exc
    return publishers


def transition(base_document, candidate_document, actor, reviewers):
    """Check one append against a trusted base. None means preflight only."""
    load(base_document)
    load(candidate_document)
    events = candidate_document["events"]
    if events[:-1] != base_document["events"]:
        raise ValueError("append exactly one decision and preserve every earlier event")
    event = events[-1]
    if _handle(actor) != event["actor"]:
        raise ValueError("publisher decision actor does not match the submitter")
    if reviewers is None:
        return
    if not isinstance(reviewers, (set, frozenset)):
        raise ValueError("expected a set of independently verified reviewers")
    verified = {_handle(r) for r in reviewers}
    if len(verified) != len(reviewers) or not verified.issuperset(event["reviewers"]):
        raise ValueError("missing or ambiguous independent approvals for this revision")
