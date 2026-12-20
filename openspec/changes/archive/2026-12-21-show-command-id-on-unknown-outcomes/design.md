## Design

Keep the ID from the operation that owns it. Present it in the shared
terminal failure formatter, escaping control characters. Keep detailed
operation-specific guidance and recovery commands, and leave JSON
serialization unchanged. A preparation failure may say that the Message
was not sent only when the CLI knows it never submitted the body.
