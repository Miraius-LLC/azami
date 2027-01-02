# Tasks

## 1. Identify the configuration file

- [x] 1.1 Start the executable with missing, unreadable, misspelled, mistyped, and malformed configuration files. Verify the code, retry safety, next command, exit status, both languages, and that no value reaches the terminal, JSON, or log.
- [x] 1.2 Document the recovery in the CLI conventions.

## 2. Identify the occupied port

- [x] 2.1 Start the executable while another program holds the API port, while another program holds the health check port, and while the same Server runs. Verify the listener, port, next command, exit status, and both languages.
- [x] 2.2 Document the code in the CLI conventions.

## 3. Distinguish refused enrollment settings

- [x] 3.1 Start the executable on a Ledger awaiting a reset, with a bootstrap digest that differs from the reset, and with a retired digest. Verify the cause, next command, exit status, both languages, and that no digest or database URL reaches the output or log.
- [x] 3.2 Document the causes in the Server guide.

## 4. Identify unusable port settings

- [x] 4.1 Start the executable with a malformed API port, a listener without a port, a zero health port, a zero `PORT`, and equal API and health ports. Verify the code, setting, next command, exit status, both languages, and that no rejected value is shown.
- [x] 4.2 Document the codes in the CLI conventions.
