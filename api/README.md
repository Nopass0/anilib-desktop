# animelib-api

Строго типизированная библиотека (Bun + TypeScript) для API сайта AnimeLib (сеть lib.social).
Все публичные функции задокументированы JSDoc.

## Как устроен API

| Что | Значение |
|---|---|
| База | `https://api.cdnlibs.org/api` |
| Заголовки | `Site-Id: 5` (аниме), реалистичный `User-Agent` (иначе DDoS-Guard отдаёт HTML 403), `Origin/Referer: https://v5.animelib.org` |
| Авторизация | OAuth2 (code + PKCE, client_id=1). Токен: `Authorization: Bearer <access_token>`. **Одних cookie недостаточно** — токен лежит в `localStorage["auth"]` |
| Пагинация | `page`, 60 элементов; `seed` держит порядок стабильным; `links.next` / `meta.has_next_page` |

## Авторизация

В консоли браузера на сайте: `copy(localStorage.getItem("auth"))` → сохраните в `auth.json`.
Токен живёт ~31 день, при истечении библиотека сама обновляет его через `refresh_token` и перезаписывает файл.
Cookie-экспорт (JSON) тоже поддерживается (`cookiesFile`), но API он не авторизует.

## Использование

```ts
import { AnimeLib, TitleStatusId } from "./src/index.ts";

const lib = await AnimeLib.create({ authFile: "auth.json" });

// поиск + фильтры (жанры по имени → id)
const genres = await lib.meta.genreIds(["Фэнтези"]);
const page = await lib.anime.search({
  q: "маг", genres, status: [TitleStatusId.Ongoing],
  yearMin: 2025, sortBy: "rate_avg", sortType: "desc", votesMin: 50,
});
for (const t of page.items) console.log(t.rus_name, t.rating.average, t.cover.default);

// все страницы лениво
for await (const t of lib.anime.iterate({ status: [1] }, { maxItems: 200 })) { /* ... */ }

const d = await lib.anime.get(page.items[0]!.slug_url); // описание, жанры, студия, расписание серий
const eps = await lib.episodes.list(d.id);               // серии
const ep = await lib.episodes.get(eps[0]!.id);           // плееры/озвучки
const url = lib.episodes.watchUrl(d.slug_url, ep.id);    // ссылка на просмотр
const c = await lib.comments.list({ postId: d.id });     // комментарии (root + replies)

// личное (нужен токен)
const folders = await lib.users.folders();                       // Смотрю / Запланировано / Просмотрено ...
const watched = await lib.users.allBookmarks({ status: 24 });
```

Фильтры каталога (`CatalogFilter`): `q`, `types`, `status`, `scanlateStatus`, `genres`/`genresExclude`, `tags`/`tagsExclude`,
`ageRestriction`, `yearMin/Max`, `episodesMin/Max`, `ratingMin/Max` (балл 0–10), `votesMin/Max`, `bookmarks`/`bookmarksExclude`,
`sortBy` (`rating_score`, `rate_avg`, `views`, `episodes_count`, `releaseDate`, `last_episode_at`, `created_at`, `name`, `rus_name`), `sortType`, `include`.
Для среднего балла в списках добавляйте `include: ["rate", "rate_avg"]`.

## CLI

Из корня репозитория сначала установите зависимости: `bun install --cwd api --frozen-lockfile`.

```
bun run cli search "магия" --genres=Фэнтези,Драма --status=1 --sort=rate_avg --pages=2
bun run cli show 21371--sousou-no-frieren-anime
bun run cli episodes 21371
bun run cli comments 21371
bun run cli folders
bun run cli list 24
```

## Скрипты

* `bun run smoke` — живая проверка всех эндпоинтов.
* `bun run report` — профиль вкуса + свежие релизы, не добавленные в ваши списки → `out/report.md`.

## Известные нюансы

* Сервер ограничивает частоту (429): клиент по умолчанию делает паузу 300 мс и повторяет запрос с экспоненциальной задержкой.
* Личные оценки (`rating.user`) приходят `0`, если тайтл вами не оценён.
* Серверные значения фильтра `caution` (возрастной рейтинг) и `scanlate_status` проверены лишь частично.
