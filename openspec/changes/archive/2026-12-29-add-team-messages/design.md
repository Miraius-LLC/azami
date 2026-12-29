# Team Messages

Resolve the sender and one recipient under existing Team and Member authority,
then pin them through the write. Commit the Message, inbox entry, and command
result together. Scoped lookup returns the original identity and the current
delivery projection. Exact read and pagination apply current authority.
Retention and quotas are part of private storage and permit no partial write.

The [direct delivery change](../../deliver-directly/proposal.md) owns routing,
admission, and delivery outcomes after the write commits. The Message remains
readable by its authorized recipient even while the delivery is pending.
