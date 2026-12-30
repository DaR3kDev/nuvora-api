-- What nobody uses any more is not kept.
BEGIN;
-- To forget the sessions that ended, with their address and their device, without reading all of them.
CREATE INDEX `auth_sessions_expires` ON `auth_sessions` (`expires_at`);
-- The codes of version 2, which could have the emails that 0002 removed from the users.
DELETE FROM `auth_verifications`;
COMMIT;
