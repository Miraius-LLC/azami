SELECT d.delivery_id, d.team_id, d.member_id, s.pane_id, s.window_id, d.kind,
                        COALESCE(m.command_id, '') AS command_id,
                        COALESCE(m.source_team, e.run_id, '') AS source_team,
                        COALESCE(m.source_member, e.actor_member_id, '') AS source_member,
                        COALESCE(m.announcement, 0) AS announcement, b.body, d.notice_body,
                        r.body AS report_body, e.transition AS report_event,
                        CASE WHEN d.kind = 'non_delivery' OR e.run_id IS NOT NULL THEN
(SELECT first.transition FROM azami_ledger_events first
                         WHERE first.run_id = CASE WHEN d.kind = 'non_delivery'
                             THEN d.team_id ELSE e.run_id END
                         ORDER BY first.sequence LIMIT 1) END AS team_start,
                        original.team_id AS original_team, original.member_id AS original_member,
                        (SELECT name FROM azami_active_team_names WHERE run_id = original.team_id)
                            AS original_team_name,
                        (SELECT name FROM azami_active_team_names WHERE run_id =
                            CASE WHEN d.kind = 'non_delivery' THEN d.team_id END)
                            AS sender_team_name,
                        COALESCE(m.accepted_ms, e.occurred_at) AS written_ms,
                        (original.input_unknown = 1 OR (original.input_unknown = 0
                            AND original.state = 'waiting' AND COALESCE(original.offer_route = 'direct', FALSE)))
                            AS original_unknown,
                        COALESCE(original.offer_route = 'direct' OR (original.state = 'waiting' AND original.offer_route IS NULL AND original.started_ms IS NULL
         AND original.input_unknown = 0
         AND NOT EXISTS (SELECT 1 FROM azami_ledger_events
             WHERE run_id = original.team_id AND causation_id = original.delivery_id
               AND event_id COLLATE "C" >= 'message-notice-offer:' || original.delivery_id || ':'
               AND event_id COLLATE "C" < 'message-notice-offer:' || original.delivery_id || ';')), FALSE)
                            AS legacy_expiry_waiting,
                        (original.state = 'handed_off' OR original.started_ms IS NOT NULL)
                            AS original_delivered
                 FROM azami_delivery_seats s
                 JOIN azami_direct_deliveries d USING (team_id, member_id)
                 LEFT JOIN LATERAL (SELECT delivery_id, team_id, member_id, input_unknown, state, started_ms, offer_route
                FROM azami_direct_deliveries WHERE delivery_id =
                    CASE WHEN d.kind = 'non_delivery' THEN substr(d.delivery_id, $6) END
                OFFSET 0) original ON TRUE
                 LEFT JOIN azami_messages m ON m.sequence = d.message_sequence
                 LEFT JOIN azami_message_bodies b ON b.sequence = m.sequence
                 LEFT JOIN azami_report_content r ON r.event_sequence = d.event_sequence
                 LEFT JOIN azami_ledger_events e ON e.sequence = d.event_sequence
                 WHERE s.node_id = $1 AND (CAST($2 AS TEXT) IS NULL OR s.pane_id = $2 OR s.window_id = $4)
                   AND d.state = 'waiting' AND s.session_id <> ''
                   AND ((m.expires_ms > $3 AND b.sequence IS NOT NULL)
                     OR (r.event_sequence IS NOT NULL AND e.occurred_at > $5))
                   AND (d.offer_route IS NULL OR d.offer_route = 'direct')
                   AND (d.kind <> 'message' OR NOT EXISTS (
                       SELECT 1 FROM azami_message_notices n
                       WHERE n.command_id = m.command_id AND n.state = 'admitted'
                   ))
                 ORDER BY COALESCE(d.message_sequence, d.event_sequence), d.delivery_id;
