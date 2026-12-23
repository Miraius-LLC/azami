    #[cfg(unix)]
    #[test]
    #[ignore = "requires an isolated PostgreSQL 19 proxy and cluster"]
    fn postgres_command_census() {
        run_member_report_fixture(async || {
            let url = azami_storage::test_postgres_url("AZAMI_CENSUS_URL").unwrap();
            member_report_contract(ServerFixture::with_database_url("census", Some(&url)), Addition::Vacant, None).await;
        });
    }
