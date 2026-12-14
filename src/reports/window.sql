-- Convert each local midnight independently, including on daylight saving changes.
WITH period AS (
    SELECT CASE WHEN ?2 THEN date(?1, '-6 days', 'weekday 1') ELSE ?1 END AS first_day,
           CASE WHEN ?2 THEN 7 ELSE 1 END AS days
)
SELECT first_day, date(first_day, printf('+%d days', days - 1)),
       strftime('%Y-%m-%dT%H:%M:%fZ', first_day, 'utc'),
       strftime('%Y-%m-%dT%H:%M:%fZ', first_day, printf('+%d days', days), 'utc'),
       unixepoch('now')
FROM period
