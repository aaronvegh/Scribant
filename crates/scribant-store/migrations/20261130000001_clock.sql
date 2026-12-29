-- The server's clock (decision 0071). Every transaction the store starts sets `coldline.now` to
-- the clock's time, and SQL reads it through `coldline_now()` in place of `now()`. A transaction
-- that has not set it fails, so no query reads the database's own clock by mistake.
CREATE FUNCTION coldline_now() RETURNS timestamptz
    LANGUAGE sql STABLE
    AS $$ SELECT current_setting('coldline.now')::timestamptz $$;
