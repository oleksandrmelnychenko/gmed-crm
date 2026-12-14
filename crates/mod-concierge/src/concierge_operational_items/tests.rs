mod work_center_tests {
    use super::super::*;

    #[test]
    fn the_assignee_hears_of_reopen_pause_cancel_and_review_decisions() {
        assert_eq!(
            assignee_notice("completed", "in_progress"),
            Some(("operational_task_reopened", "Task reopened"))
        );
        assert_eq!(
            assignee_notice("cancelled", "open"),
            Some(("operational_task_reopened", "Task reopened"))
        );
        assert_eq!(
            assignee_notice("in_progress", "on_hold"),
            Some(("operational_task_paused", "Task paused"))
        );
        assert_eq!(
            assignee_notice("open", "cancelled"),
            Some(("operational_task_cancelled", "Task cancelled"))
        );
        assert_eq!(
            assignee_notice("review", "in_progress"),
            Some((
                "operational_task_review_decision",
                "Task returned for rework"
            ))
        );
        assert_eq!(assignee_notice("open", "in_progress"), None);
        assert_eq!(assignee_notice("on_hold", "in_progress"), None);
    }

    #[test]
    fn only_completed_work_going_back_to_work_counts_as_a_reopen() {
        assert!(reopens_completed_work("completed", "in_progress"));
        assert!(reopens_completed_work("completed", "open"));
        assert!(!reopens_completed_work("completed", "completed"));
        assert!(!reopens_completed_work("completed", "cancelled"));
        assert!(!reopens_completed_work("review", "in_progress"));
    }

    #[test]
    fn checklist_steps_of_others_need_the_task_creator_or_a_higher_role() {
        let actor = Uuid::new_v4();
        let creator = Uuid::new_v4();
        assert!(can_edit_checklist_step(actor, actor, false));
        assert!(!can_edit_checklist_step(actor, creator, false));
        assert!(can_edit_checklist_step(actor, creator, true));
    }

    #[test]
    fn docx_container_accepts_utf8_and_cp437_entry_names() {
        use std::io::Write;

        let filename = "word/ä.xml";
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("[Content_Types].xml", options).unwrap();
        writer.write_all(b"<Types/>").unwrap();
        writer.start_file(filename, options).unwrap();
        writer.write_all(b"<document/>").unwrap();
        let mut bytes = writer.finish().unwrap().into_inner();
        assert!(is_docx_container(&bytes));

        let offsets: Vec<_> = bytes
            .windows(filename.len())
            .enumerate()
            .filter_map(|(offset, value)| (value == filename.as_bytes()).then_some(offset))
            .collect();
        assert_eq!(offsets.len(), 2);
        for offset in offsets {
            bytes[offset + "word/".len()] = 0xff;
        }
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        assert!(archive.by_index(1).unwrap().name().is_ok());
        assert!(is_docx_container(&bytes));
        assert!(!is_docx_container(b"not a ZIP archive"));
    }

    fn actor(user_id: Uuid, role: Role) -> AuthUser {
        AuthUser {
            selected_patient_id: None,
            user_id,
            role,
            family_id: Uuid::new_v4(),
            access_token_jti: Uuid::new_v4(),
            access_token_expires_at: Utc::now(),
        }
    }

    #[test]
    fn assignee_attaches_files_and_creator_manages_them() {
        let creator = Uuid::new_v4();
        let assignee = Uuid::new_v4();
        assert_eq!(
            attachment_access(
                &actor(assignee, Role::Interpreter),
                assignee,
                creator,
                "patient_manager",
                TaskScope::NONE
            ),
            Some(AttachmentAccess::AssigneeUploads)
        );
        assert_eq!(
            attachment_access(
                &actor(creator, Role::PatientManager),
                assignee,
                creator,
                "patient_manager",
                TaskScope::NONE
            ),
            Some(AttachmentAccess::Manage)
        );
        assert_eq!(
            attachment_access(
                &actor(Uuid::new_v4(), Role::Concierge),
                assignee,
                creator,
                "patient_manager",
                TaskScope::NONE
            ),
            None
        );
    }

    #[test]
    fn executors_do_not_see_patient_tasks_of_others() {
        assert!(!patient_scope_opens_tasks(Role::Concierge));
        assert!(!patient_scope_opens_tasks(Role::Interpreter));
        assert!(patient_scope_opens_tasks(Role::PatientManager));
        assert!(patient_scope_opens_tasks(Role::TeamleadInterpreter));
        assert!(!patient_scope_opens_tasks(Role::Billing));
        assert!(!patient_scope_opens_tasks(Role::Sales));
    }

    #[test]
    fn manager_reach_over_concierge_tasks_stays_within_its_scope() {
        let concierge = Uuid::new_v4();
        let assignee = Uuid::new_v4();
        let foreign_patient = TaskScope::NONE;
        let own_patient = TaskScope {
            patient_access: true,
            ..TaskScope::NONE
        };
        let shared_foreign_patient = TaskScope {
            project_access: true,
            ..TaskScope::NONE
        };
        let shared_without_patient = TaskScope {
            project_access: true,
            patient_access: false,
            has_patient: false,
            patient_denied: false,
        };
        let unshared_without_patient = TaskScope {
            has_patient: false,
            ..TaskScope::NONE
        };
        let view = |role: Role, scope: TaskScope| {
            can_view_operational_item(
                &actor(Uuid::new_v4(), role),
                assignee,
                concierge,
                "concierge",
                scope,
            )
        };
        let manage = |role: Role, scope: TaskScope| {
            can_mutate_operational_item(&actor(Uuid::new_v4(), role), concierge, "concierge", scope)
        };

        assert!(!view(Role::PatientManager, foreign_patient));
        assert!(!manage(Role::PatientManager, foreign_patient));
        assert!(view(Role::PatientManager, own_patient));
        assert!(manage(Role::PatientManager, own_patient));
        assert!(view(Role::PatientManager, shared_foreign_patient));
        assert!(!manage(Role::PatientManager, shared_foreign_patient));
        assert!(manage(Role::PatientManager, shared_without_patient));
        assert!(!view(Role::PatientManager, unshared_without_patient));

        for role in [Role::Billing, Role::Sales] {
            assert!(!view(role, foreign_patient), "{role:?}");
            assert!(!view(role, own_patient), "{role:?}");
            assert!(!view(role, unshared_without_patient), "{role:?}");
            assert!(view(role, shared_foreign_patient), "{role:?}");
            assert!(!manage(role, shared_foreign_patient), "{role:?}");
            assert!(manage(role, shared_without_patient), "{role:?}");
        }

        assert!(view(Role::Ceo, foreign_patient));
        assert!(manage(Role::Ceo, foreign_patient));
        for scope in [foreign_patient, own_patient, shared_without_patient] {
            assert!(view(Role::CeoAssistant, scope));
            assert!(!manage(Role::CeoAssistant, scope));
        }
        let assistant = actor(Uuid::new_v4(), Role::CeoAssistant);
        assert!(can_mutate_operational_item(
            &assistant,
            assistant.user_id,
            "ceo_assistant",
            TaskScope::NONE
        ));

        assert!(can_view_operational_item(
            &actor(Uuid::new_v4(), Role::TeamleadInterpreter),
            assignee,
            Uuid::new_v4(),
            "interpreter",
            TaskScope::NONE
        ));
    }

    #[test]
    fn concierge_deletion_is_creator_only_in_every_status() {
        let creator = Uuid::new_v4();
        let owner = actor(creator, Role::Concierge);
        let peer_or_assignee = actor(Uuid::new_v4(), Role::Concierge);
        for status in [
            "open",
            "in_progress",
            "on_hold",
            "review",
            "completed",
            "cancelled",
        ] {
            for has_work in [false, true] {
                let task = OperationalItemDeletion {
                    assigned_by: creator,
                    assigned_by_role: "concierge",
                    scope: TaskScope::NONE,
                    status,
                    archived: false,
                    has_work,
                    has_children: false,
                    workflow_checklist_task: false,
                };
                assert!(validate_operational_item_deletion(&owner, &task).is_ok());
                assert_eq!(
                    validate_operational_item_deletion(&peer_or_assignee, &task)
                        .unwrap_err()
                        .0,
                    StatusCode::FORBIDDEN
                );
            }
        }
    }

    #[test]
    fn task_deletion_retains_children_archive_and_other_role_guards() {
        let creator = Uuid::new_v4();
        let owner = actor(creator, Role::Concierge);
        let manager = actor(Uuid::new_v4(), Role::PatientManager);
        let mut task = OperationalItemDeletion {
            assigned_by: creator,
            assigned_by_role: "concierge",
            scope: TaskScope {
                patient_access: true,
                ..TaskScope::NONE
            },
            status: "open",
            archived: false,
            has_work: false,
            has_children: false,
            workflow_checklist_task: false,
        };
        assert!(validate_operational_item_deletion(&manager, &task).is_ok());
        task.has_work = true;
        assert_eq!(
            validate_operational_item_deletion(&manager, &task)
                .unwrap_err()
                .0,
            StatusCode::CONFLICT
        );
        task.has_children = true;
        assert_eq!(
            validate_operational_item_deletion(&owner, &task)
                .unwrap_err()
                .1,
            "Delete subtasks and events before deleting this task"
        );
        task.has_children = false;
        task.archived = true;
        assert_eq!(
            validate_operational_item_deletion(&owner, &task)
                .unwrap_err()
                .1,
            "Restore the archived task before deleting it"
        );
    }

    #[test]
    fn checklist_tasks_cannot_be_deleted_even_by_their_creator() {
        let creator = Uuid::new_v4();
        let task = OperationalItemDeletion {
            assigned_by: creator,
            assigned_by_role: "concierge",
            scope: TaskScope::NONE,
            status: "open",
            archived: false,
            has_work: false,
            has_children: false,
            workflow_checklist_task: true,
        };
        for auth in [
            actor(creator, Role::Concierge),
            actor(Uuid::new_v4(), Role::Ceo),
        ] {
            assert_eq!(
                validate_operational_item_deletion(&auth, &task).unwrap_err(),
                (StatusCode::CONFLICT, WORKFLOW_CHECKLIST_TASK_DELETE_MESSAGE)
            );
        }
    }

    #[test]
    fn concierge_can_assign_to_self_and_collaborate_on_an_assigned_parent() {
        let concierge = actor(Uuid::new_v4(), Role::Concierge);
        let manager = Uuid::new_v4();
        assert!(can_assign_operational_role(concierge.role, "concierge"));
        assert!(can_collaborate_on_operational_item(
            &concierge,
            concierge.user_id,
            manager,
            "ceo",
            TaskScope::NONE
        ));
        assert!(!can_mutate_operational_item(
            &concierge,
            manager,
            "ceo",
            TaskScope::NONE
        ));
        assert!(!can_collaborate_on_operational_item(
            &concierge,
            Uuid::new_v4(),
            manager,
            "ceo",
            TaskScope::NONE
        ));
    }

    #[test]
    fn ceo_assistant_changes_only_its_own_tasks_and_reads_concierge_tasks() {
        let assistant = actor(Uuid::new_v4(), Role::CeoAssistant);
        let concierge = Uuid::new_v4();
        assert!(!can_mutate_operational_item(
            &assistant,
            concierge,
            "concierge",
            TaskScope::PATIENT_OPENED
        ));
        assert!(!can_collaborate_on_operational_item(
            &assistant,
            Uuid::new_v4(),
            concierge,
            "concierge",
            TaskScope::PATIENT_OPENED
        ));
        assert!(can_view_operational_item(
            &assistant,
            Uuid::new_v4(),
            concierge,
            "concierge",
            TaskScope::NONE
        ));
        assert!(can_mutate_operational_item(
            &assistant,
            assistant.user_id,
            "ceo_assistant",
            TaskScope::NONE
        ));
        assert!(can_assign_operational_role(Role::CeoAssistant, "concierge"));
        let shared_without_patient = TaskScope {
            project_access: true,
            patient_access: false,
            has_patient: false,
            patient_denied: false,
        };
        for (role, scope) in [
            (Role::PatientManager, TaskScope::PATIENT_OPENED),
            (Role::Billing, shared_without_patient),
            (Role::Sales, shared_without_patient),
        ] {
            assert!(can_mutate_operational_item(
                &actor(Uuid::new_v4(), role),
                concierge,
                "concierge",
                scope
            ));
        }
    }

    #[test]
    fn hold_transitions_preserve_approval_permissions() {
        for can_review in [false, true] {
            assert!(is_valid_status("on_hold"));
            assert!(is_allowed_status_transition("open", "on_hold", can_review));
            assert!(is_allowed_status_transition(
                "in_progress",
                "on_hold",
                can_review
            ));
            assert!(is_allowed_status_transition(
                "on_hold",
                "in_progress",
                can_review
            ));
            assert!(!is_allowed_status_transition(
                "completed",
                "on_hold",
                can_review
            ));
            assert!(!is_allowed_status_transition(
                "cancelled",
                "on_hold",
                can_review
            ));
            assert!(!is_allowed_status_transition(
                "on_hold",
                "completed",
                can_review
            ));
        }
        assert!(!is_allowed_status_transition("on_hold", "cancelled", false));
        assert!(is_allowed_status_transition("on_hold", "cancelled", true));
    }

    fn valid_schedule(
        kind: &str,
        start: Option<&str>,
        end: Option<&str>,
        due: Option<&str>,
    ) -> bool {
        validate_item_fields(
            kind, "Test", None, None, due, start, end, None, "normal", None, "internal", None,
            None, None, None, None, None, None,
        )
        .is_ok()
    }

    #[test]
    fn task_intervals_validate_without_requiring_dates_on_legacy_tasks() {
        let early = Some("2026-09-10T09:00:00Z");
        let late = Some("2026-09-10T10:00:00Z");
        assert!(valid_schedule("task", early, None, late));
        assert!(valid_schedule("task", None, None, late));
        assert!(valid_schedule("task", early, None, None));
        assert!(valid_schedule("task", None, None, None));
        assert!(!valid_schedule("task", early, None, early));
        assert!(!valid_schedule("task", late, None, early));
        assert!(!valid_schedule("task", early, late, None));
        assert!(!valid_schedule("task", Some("bad-date"), None, late));
    }

    #[test]
    fn event_schedule_invariants_are_preserved() {
        let early = Some("2026-09-10T09:00:00Z");
        let late = Some("2026-09-10T10:00:00Z");
        assert!(valid_schedule("event", early, late, None));
        assert!(valid_schedule("event", early, None, None));
        assert!(!valid_schedule("event", None, late, None));
        assert!(!valid_schedule("event", late, early, None));
        assert!(!valid_schedule("event", early, late, late));
    }

    #[test]
    fn explicit_patient_deny_blocks_view_collaboration_and_mutation() {
        let creator = Uuid::new_v4();
        let assignee = Uuid::new_v4();
        let denied_scope = TaskScope::PATIENT_OPENED.with_patient_denied(true);
        assert!(!denied_scope.patient_access);
        assert!(denied_scope.patient_denied);
        for role in [
            Role::CeoAssistant,
            Role::PatientManager,
            Role::TeamleadInterpreter,
        ] {
            let user = actor(Uuid::new_v4(), role);
            assert!(!can_view_operational_item(
                &user,
                assignee,
                creator,
                "concierge",
                denied_scope,
            ));
            assert!(!can_collaborate_on_operational_item(
                &user,
                assignee,
                creator,
                "concierge",
                denied_scope,
            ));
            assert!(!can_mutate_operational_item(
                &user,
                creator,
                "concierge",
                denied_scope,
            ));
        }
    }

    #[test]
    fn only_concierge_service_roles_can_link_tasks_to_services() {
        for role in [Role::Ceo, Role::PatientManager, Role::Concierge] {
            assert!(can_link_concierge_service(role));
        }
        for role in [
            Role::CeoAssistant,
            Role::Billing,
            Role::Sales,
            Role::TeamleadInterpreter,
            Role::Interpreter,
            Role::ItAdmin,
            Role::Patient,
        ] {
            assert!(!can_link_concierge_service(role));
        }
    }
}
