CREATE TABLE domain_events (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL UNIQUE DEFAULT ('EVT-' || lower(hex(randomblob(16)))),
    profile_id TEXT NOT NULL DEFAULT '',
    entity_kind TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    payload TEXT NOT NULL CHECK (json_valid(payload)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TRIGGER domain_events_retention
AFTER INSERT ON domain_events
BEGIN
    DELETE FROM domain_events WHERE sequence <= NEW.sequence - 10000;
END;

CREATE TRIGGER event_task_created
AFTER INSERT ON tasks
BEGIN
    INSERT INTO domain_events (entity_kind, entity_id, kind, payload)
    VALUES ('task', NEW.id, 'task.created',
        json_object('state', json_extract(NEW.payload, '$.state')));
END;

CREATE TRIGGER event_task_changed
AFTER UPDATE OF payload ON tasks
WHEN json_extract(OLD.payload, '$.state') IS NOT json_extract(NEW.payload, '$.state')
    OR json_extract(OLD.payload, '$.spent_micros') IS NOT json_extract(NEW.payload, '$.spent_micros')
BEGIN
    INSERT INTO domain_events (entity_kind, entity_id, kind, payload)
    VALUES ('task', NEW.id, 'task.changed',
        json_object('state', json_extract(NEW.payload, '$.state'),
            'spent_micros', json_extract(NEW.payload, '$.spent_micros')));
END;

CREATE TRIGGER event_run_started
AFTER INSERT ON runs
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'run', NEW.id, 'run.started',
        json_object('task_id', NEW.task_id, 'status', NEW.status));
END;

CREATE TRIGGER event_run_finished
AFTER UPDATE OF status ON runs
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'run', NEW.id, 'run.finished',
        json_object('task_id', NEW.task_id, 'status', NEW.status, 'outcome', NEW.outcome));
END;

CREATE TRIGGER event_loop_started
AFTER INSERT ON loop_runs
BEGIN
    INSERT INTO domain_events (entity_kind, entity_id, kind, payload)
    VALUES ('loop_run', NEW.id, 'loop.started',
        json_object('definition_id', NEW.definition_id, 'status', NEW.status));
END;

CREATE TRIGGER event_loop_changed
AFTER UPDATE OF status, phase, outcome ON loop_runs
BEGIN
    INSERT INTO domain_events (entity_kind, entity_id, kind, payload)
    VALUES ('loop_run', NEW.id, 'loop.changed',
        json_object('status', NEW.status, 'phase', NEW.phase, 'outcome', NEW.outcome));
END;

CREATE TRIGGER event_agent_published
AFTER INSERT ON agent_definitions
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'agent', NEW.id, 'agent.published',
        json_object('revision', NEW.revision));
END;

CREATE TRIGGER event_agent_archived
AFTER DELETE ON agent_active
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (OLD.profile_id, 'agent', OLD.id, 'agent.archived', json_object('revision', OLD.revision));
END;

CREATE TRIGGER event_connection_bound
AFTER INSERT ON connections
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'connection', NEW.id, 'connection.bound',
        json_object('status', NEW.status, 'disabled', NEW.disabled));
END;

CREATE TRIGGER event_connection_changed
AFTER UPDATE OF status, disabled ON connections
WHEN OLD.status IS NOT NEW.status OR OLD.disabled IS NOT NEW.disabled
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'connection', NEW.id, 'connection.changed',
        json_object('status', NEW.status, 'disabled', NEW.disabled));
END;

CREATE TRIGGER event_firing_created
AFTER INSERT ON automation_firings
BEGIN
    INSERT INTO domain_events (entity_kind, entity_id, kind, payload)
    VALUES ('firing', NEW.id, 'firing.created',
        json_object('definition_id', NEW.definition_id, 'status', NEW.status));
END;

CREATE TRIGGER event_firing_changed
AFTER UPDATE OF status, attempts ON automation_firings
BEGIN
    INSERT INTO domain_events (entity_kind, entity_id, kind, payload)
    VALUES ('firing', NEW.id, 'firing.changed',
        json_object('definition_id', NEW.definition_id, 'status', NEW.status,
            'attempts', NEW.attempts));
END;

CREATE TRIGGER event_proposal_created
AFTER INSERT ON proposals
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'proposal', NEW.id, 'proposal.created',
        json_object('instance_id', NEW.instance_id, 'status', NEW.status));
END;

CREATE TRIGGER event_proposal_changed
AFTER UPDATE OF status ON proposals
BEGIN
    INSERT INTO domain_events (profile_id, entity_kind, entity_id, kind, payload)
    VALUES (NEW.profile_id, 'proposal', NEW.id, 'proposal.changed',
        json_object('instance_id', NEW.instance_id, 'status', NEW.status, 'task_id', NEW.task_id));
END;
