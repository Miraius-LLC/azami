CREATE TABLE azami_delivery_references (
    digest BYTEA PRIMARY KEY NOT NULL,
    delivery_id TEXT NOT NULL,
    bind_command_id TEXT NOT NULL
);
