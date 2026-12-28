    use super::*;
    use std::io::Cursor;

    #[test]
    fn strict_artist_matching_blocks_false_positives() {
        assert_eq!(artist_match_score("FACE", "FaceOFF"), 0.0);
        assert_eq!(artist_match_score("FACE", "Пропаганда"), 0.0);
        assert_eq!(artist_match_score("FACE", "ELGO"), 0.0);
        assert_eq!(artist_match_score("FACE", "Рабфак"), 0.0);
        assert_eq!(artist_match_score("FACE", "FACE"), 1.0);
        assert_eq!(artist_match_score("FACE", "FACE, Yanix"), 1.0);
        assert_eq!(text_contains_artist_whole_words("FACE", "FaceOFF - Лабиринт зеркал"), 0.0);
        assert_eq!(text_contains_artist_whole_words("FACE", "FACE - ЛАБИРИНТ"), 1.0);
        assert!(has_unwanted_variant("ЛАБИРИНТ", "FACE - ЛАБИРИНТ (slowed + reverb)"));
        assert!(!has_unwanted_variant("ЛАБИРИНТ", "FACE - ЛАБИРИНТ"));
    }

    #[test]
    #[ignore]
    fn live_sc_fallback_and_rodio_decode_face_tracks() {
        let samples = [
            ("FACE", "ЛАБИРИНТ", 169u64),
            ("FACE", "ПОДРУГА ПОДРУГ", 164u64),
            ("FACE", "СПАСАТЕЛЬНЫЙ КРУГ", 153u64),
            ("FACE", "МОЙ КАЛАШНИКОВ", 148u64),
        ];
        for (artist, title, dur) in samples {
            let entry = ParsedExternalTrack {
                title: title.to_string(),
                artist: artist.to_string(),
                album: "Spotify".to_string(),
                duration_seconds: dur,
                cover_url: None,
                sc_id: None,
                sc_permalink_url: None,
                sc_playable: false,
                    is_explicit: false,
            };
            let tr = search_soundcloud_fallback(&entry, "spotify")
                .unwrap_or_else(|| panic!("Не найден на SoundCloud: {} - {}", artist, title));
            println!(
                "MATCHED: {} - {} ({}s) -> {}",
                tr.artist, tr.title, tr.duration_seconds, tr.audio_url
            );
            let bytes = download_soundcloud_audio_bytes(&tr.audio_url)
                .unwrap_or_else(|e| panic!("Не скачался {}: {}", title, e));
            assert!(bytes.len() > 100_000, "Слишком маленький файл для {}", title);
            let dec = rodio::Decoder::new(Cursor::new(bytes))
                .unwrap_or_else(|e| panic!("Rodio не декодировал {}: {}", title, e));
            use rodio::Source;
            println!(
                "DECODED OK: {} channels={}, sample_rate={}",
                title,
                dec.channels(),
                dec.sample_rate()
            );
        }
    }

    #[test]
    #[ignore]
    fn live_face_artist_profile_and_lyrics() {
        let prof = fetch_soundcloud_artist_profile("FACE", None).expect("FACE SC profile");
        println!(
            "SC PROFILE: id={} name={} followers={} tracks={}",
            prof.id, prof.name, prof.likes_count, prof.all_tracks.len()
        );
        for t in prof.popular_tracks.iter().take(6) {
            println!("  TRACK: {} - {} ({}s)", t.artist, t.title, t.duration_seconds);
        }
        let lyr = providers::fetch_lyrics(None, "", "ЛАБИРИНТ", "FACE", "Spotify", 169)
            .expect("FACE lyrics");
        let sample = lyr
            .plain_lyrics
            .as_deref()
            .or(lyr.synced_lyrics.as_deref())
            .unwrap_or("");
        let first_lines: Vec<&str> = sample.lines().take(3).collect();
        println!("LYRICS FIRST 3 LINES: {:?}", first_lines);
        assert!(
            !sample.contains("кривых зеркал"),
            "Попался чужой текст FaceOFF!"
        );
    }

    #[test]
    #[ignore]
    fn live_spotify_and_sc_wave_bodroe_lyubimoe_russkiy() {
        let seeds = vec!["FACE".to_string(), "Платина".to_string(), "NEMIGA".to_string()];
        let empty = HashSet::new();
        let sp = wave_spotify(
            &seeds,
            Some("Бодрое"),
            None,
            Some("Любимое"),
            None,
            Some("Русский"),
            &empty,
        )
        .expect("wave_spotify");
        println!("SPOTIFY WAVE COUNT = {}", sp.len());
        for t in sp.iter().take(6) {
            println!("  SP: {} - {} ({}s)", t.artist, t.title, t.duration_seconds);
        }
        assert!(sp.len() >= 10, "Слишком мало треков в Spotify Wave: {}", sp.len());

        let sc = wave_soundcloud(
            &seeds,
            &[],
            Some("Бодрое"),
            None,
            Some("Любимое"),
            None,
            Some("Русский"),
            None,
            &empty,
        )
        .expect("wave_soundcloud");
        println!("SC WAVE COUNT = {}", sc.len());
        for t in sc.iter().take(6) {
            println!("  SC: {} - {} ({}s)", t.artist, t.title, t.duration_seconds);
        }
        assert!(sc.len() >= 10, "Слишком мало треков в SC Wave: {}", sc.len());
    }

    fn make_test_track(id: &str, artist: &str, title: &str, source: &str) -> TrackItem {
        TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Test Album".to_string(),
            duration_seconds: 180,
            source_type: source.to_string(),
            audio_url: format!("{}://track/{}", source, id),
            cover_url: None,
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: Some(source.to_string()),
            is_explicit: false,
        }
    }

    #[test]
    fn test_unify_three_platform_profiles_merges_and_guards_namesakes() {
        // 1. Один и тот же артист на ЯМ + Spotify + SC -> сливается в одну карточку без дублей
        let ym = providers::ArtistProfile {
            id: "12345".to_string(),
            name: "Платина".to_string(),
            cover_url: Some("https://ym.example/cover.jpg".to_string()),
            genres: vec!["rusrap".to_string()],
            tracks_count: 2,
            albums_count: 1,
            likes_count: 500_000,
            monthly_listeners: 3_000_000,
            popular_tracks: vec![make_test_track("ym-1", "Платина", "Бассок", "yandex")],
            all_tracks: vec![
                make_test_track("ym-1", "Платина", "Бассок", "yandex"),
                make_test_track("ym-2", "Платина", "Санта Клаус", "yandex"),
            ],
            albums: vec![providers::ArtistAlbum {
                id: "100".to_string(),
                title: "Sosa Muzik".to_string(),
                year: Some(2021),
                release_date: Some("2021-04-30".to_string()),
                cover_url: None,
                album_type: "album".to_string(),
            }],
            similar_artists: vec![],
        };
        let sp = providers::ArtistProfile {
            id: "sp-artist:99".to_string(),
            name: "Платина".to_string(),
            cover_url: None,
            genres: vec!["Spotify".to_string()],
            tracks_count: 2,
            albums_count: 1,
            likes_count: 400_000,
            monthly_listeners: 400_000,
            popular_tracks: vec![make_test_track("sp-1", "Платина", "Бассок (Explicit)", "spotify")],
            all_tracks: vec![
                make_test_track("sp-1", "Платина", "Бассок (Explicit)", "spotify"),
                make_test_track("sp-2", "Платина", "Эксклюзив Споти", "spotify"),
            ],
            albums: vec![providers::ArtistAlbum {
                id: "sp-album:200".to_string(),
                title: "Новый Альбом".to_string(),
                year: Some(2025),
                release_date: Some("2025-05-01".to_string()),
                cover_url: None,
                album_type: "album".to_string(),
            }],
            similar_artists: vec![providers::SimilarArtist {
                id: "sp-artist:77".to_string(),
                name: "OG Buda".to_string(),
                cover_url: None,
            }],
        };
        let sc = providers::ArtistProfile {
            id: "sc-artist:55".to_string(),
            name: "Платина".to_string(),
            cover_url: None,
            genres: vec!["SoundCloud".to_string()],
            tracks_count: 1,
            albums_count: 0,
            likes_count: 80_000,
            monthly_listeners: 80_000,
            popular_tracks: vec![],
            all_tracks: vec![make_test_track("sc-1", "Платина", "Анрелиз Демо", "soundcloud")],
            albums: vec![],
            similar_artists: vec![],
        };

        let unified = unify_three_platform_profiles(Ok(ym), Ok(sp), Ok(sc), "Платина").unwrap();
        // Приоритет Spotify: id и общие треки («Бассок») берутся из Spotify, а уникальные из ЯМ и SC добираются
        assert_eq!(unified.id, "sp-artist:99");
        assert_eq!(unified.all_tracks.len(), 4);
        assert!(unified
            .all_tracks
            .iter()
            .any(|t| t.id == "sp-1" && t.source_type == "spotify"));
        assert!(unified.all_tracks.iter().all(|t| t.id != "ym-1"));
        assert_eq!(unified.albums.len(), 2);
        assert_eq!(unified.albums[0].year, Some(2025)); // Сортировка по новизне
        assert_eq!(unified.similar_artists.len(), 1);
        assert_eq!(unified.genres, vec!["rusrap".to_string()]);

        // 2. Слабый тёзка на ЯМ (Eurodance Face 14k) vs настоящий FACE (395k) -> ЯМ отбрасывается
        let ym_face = providers::ArtistProfile {
            id: "9999".to_string(),
            name: "Face".to_string(),
            cover_url: None,
            genres: vec!["dance".to_string()],
            tracks_count: 5,
            albums_count: 1,
            likes_count: 2_000,
            monthly_listeners: 14_000,
            popular_tracks: vec![make_test_track("ym-f1", "Face", "The Rat", "yandex")],
            all_tracks: vec![
                make_test_track("ym-f1", "Face", "The Rat", "yandex"),
                make_test_track("ym-f2", "Face", "This Is The Night", "yandex"),
                make_test_track("ym-f3", "Face", "Cant You See", "yandex"),
                make_test_track("ym-f4", "Face", "So Pure", "yandex"),
            ],
            albums: vec![],
            similar_artists: vec![],
        };
        let sp_face = providers::ArtistProfile {
            id: "sp-artist:888".to_string(),
            name: "FACE".to_string(),
            cover_url: None,
            genres: vec!["Spotify".to_string()],
            tracks_count: 4,
            albums_count: 1,
            likes_count: 395_000,
            monthly_listeners: 395_000,
            popular_tracks: vec![make_test_track("sp-f1", "FACE", "ЛАБИРИНТ", "spotify")],
            all_tracks: vec![
                make_test_track("sp-f1", "FACE", "ЛАБИРИНТ", "spotify"),
                make_test_track("sp-f2", "FACE", "ЮМОРИСТ", "spotify"),
                make_test_track("sp-f3", "FACE", "ПОДРУГА ПОДРУГ", "spotify"),
                make_test_track("sp-f4", "FACE", "Forever Young", "spotify"),
            ],
            albums: vec![],
            similar_artists: vec![],
        };
        let face_res = unify_three_platform_profiles(Ok(ym_face), Ok(sp_face), Err("no sc".into()), "FACE").unwrap();
        assert_eq!(face_res.id, "sp-artist:888");
        assert!(face_res.all_tracks.iter().all(|t| t.title != "The Rat"));
    }

    #[test]
    fn test_wave_language_and_query_filters() {
        // Английский отсекает кириллицу, японский и испанские акценты
        assert!(matches_wave_language_filter("The Weeknd", "Blinding Lights", Some("Английский"), false));
        assert!(!matches_wave_language_filter("Платина", "Бассок", Some("Английский"), false));
        assert!(!matches_wave_language_filter("Bad Bunny", "Tití Me Preguntó", Some("Английский"), false));
        assert!(!matches_wave_language_filter("YOASOBI", "アイドル", Some("Английский"), false));

        // Без слов отсекает вокал/фиты и пропускает инструменталы
        assert!(!matches_wave_language_filter("Drake", "Sicko Mode (feat. Travis Scott)", Some("Без слов"), true));
        assert!(!matches_wave_language_filter("Artist", "Song Official Lyrics", Some("Без слов"), true));
        assert!(matches_wave_language_filter("Lofi Girl", "Midnight Rain Study Beat", Some("Без слов"), true));

        // Русский пропускает кириллицу и верифицированные русские плейлисты
        assert!(matches_wave_language_filter("FACE", "ЛАБИРИНТ", Some("Русский"), false));
        assert!(matches_wave_language_filter("FACE", "Forever Young", Some("Русский"), true));
        assert!(!matches_wave_language_filter("Drake", "God's Plan", Some("Русский"), false));

        // Проверяем что все фильтры генерируют непустые целевые запросы
        for mood in ["Спокойное", "Бодрое", "Грустное", "Весёлое", "Мрачное", "Романтичное"] {
            let qs = build_wave_playlist_queries(Some(mood), None, None, None, Some("Русский"));
            assert!(!qs.is_empty(), "Пустые запросы для mood={}", mood);
        }
        for act in ["Для фокуса", "В дорогу", "Тренировка", "Вечерний чилл", "Ночью", "Для кода"] {
            let qs = build_wave_playlist_queries(None, Some(act), None, None, Some("Английский"));
            assert!(!qs.is_empty(), "Пустые запросы для activity={}", act);
        }
        for genre in ["Рок", "Инди", "Электроника", "Хип-хоп", "Лоу-фай", "Акустика"] {
            let qs = build_wave_playlist_queries(None, None, None, Some(genre), Some("Любой"));
            assert!(!qs.is_empty(), "Пустые запросы для genre={}", genre);
        }
    }

    #[test]
    #[ignore]
    fn live_wave_filters_matrix() {
        let seeds = vec!["FACE".to_string(), "Платина".to_string()];
        let empty = HashSet::new();
        let cases: Vec<(&str, Option<&str>, Option<&str>, Option<&str>, Option<&str>, Option<&str>)> = vec![
            ("Рок + Английский", None, None, None, Some("Рок"), Some("Английский")),
            ("Лоу-фай + Без слов", None, None, None, Some("Лоу-фай"), Some("Без слов")),
            ("Грустное + Русский", Some("Грустное"), None, None, None, Some("Русский")),
            ("Популярное + Электроника", None, None, Some("Популярное"), Some("Электроника"), None),
        ];
        for (label, mood, act, ch, genre, lang) in cases {
            let sp = wave_spotify(&seeds, mood, act, ch, genre, lang, &empty).expect(label);
            let sc = wave_soundcloud(&seeds, &[], mood, act, ch, genre, lang, None, &empty).expect(label);
            println!("=== {} | SP={} SC={} ===", label, sp.len(), sc.len());
            for t in sp.iter().take(3) {
                println!("  SP: {} - {}", t.artist, t.title);
            }
            for t in sc.iter().take(3) {
                println!("  SC: {} - {}", t.artist, t.title);
            }
            assert!(sp.len() >= 8, "SP too few for {}: {}", label, sp.len());
            assert!(sc.len() >= 8, "SC too few for {}: {}", label, sc.len());
        }
    }

    #[test]
    fn test_isrc_year_and_ai_slop_filter() {
        // ISRC year parsing
        assert_eq!(parse_isrc_year("RUA1D2628686"), Some(2026));
        assert_eq!(parse_isrc_year("FR96X2672055"), Some(2026));
        assert_eq!(parse_isrc_year("QZTBC2561076"), Some(2025));
        assert_eq!(parse_isrc_year("USUG11900123"), Some(2019));
        assert_eq!(parse_isrc_year("USA560555952"), Some(2005));

        // Old year in title
        assert!(title_mentions_old_year("Мот - Паруса (2019)", 2026));
        assert!(title_mentions_old_year("Best Hits 2022 Mix", 2026));
        assert!(!title_mentions_old_year("Новый трек 2026", 2026));
        assert!(!title_mentions_old_year("1000000 Views", 2026));

        // AI filter catches real AI slop across all 3 platforms without false positives
        assert!(is_ai_generated_text("Track (AI Cover)"));
        assert!(is_ai_generated_text("Made with Suno v4"));
        assert!(is_ai_generated_text("Нейрокавер на КиШ"));
        assert!(is_ai_generated_text("Создано в Udio #ai"));
        assert!(is_known_ai_artist("The Velvet Sundown"));
        assert!(is_known_ai_artist("Breaking Rust"));

        // Zero false positives on real musicians / words containing "ai" or "udio"
        assert!(!is_ai_generated_text("Audio Slave — Studio Live"));
        assert!(!is_ai_generated_text("Train in the Rain — Saint Main"));
        assert!(!is_known_ai_artist("Daft Punk"));
        assert!(!is_known_ai_artist("Платина, OG Buda"));

        // Raw SoundCloud JSON with innocent title but Suno tag in tag_list/description
        let sc_ai = serde_json::json!({
            "title": "Midnight Dreams",
            "user": { "username": "randomuser" },
            "tag_list": "rock #suno #aimusic",
            "description": "Created with suno.com"
        });
        assert!(is_ai_sc_track_json(&sc_ai));

        // Raw Yandex Music JSON with AI label
        let ym_ai = serde_json::json!({
            "title": "Летний вечер",
            "artists": [{ "name": "Обычный ник" }],
            "albums": [{ "title": "Сингл", "labels": [{ "name": "Suno AI Music" }] }]
        });
        assert!(is_ai_ym_track_json(&ym_ai));
    }

    #[test]
    #[ignore]
    fn live_wave_novinki_spotify_and_sc() {
        let seeds = vec!["FACE".to_string(), "Платина".to_string()];
        let empty = HashSet::new();
        let sp = wave_spotify(&seeds, None, None, Some("Новинки"), None, Some("Русский"), &empty)
            .expect("SP Novinki Rus");
        println!("=== SP Новинки + Русский ({}) ===", sp.len());
        for t in sp.iter().take(6) {
            println!("  SP: {} - {}", t.artist, t.title);
        }
        assert!(sp.len() >= 8, "Слишком мало новинок SP: {}", sp.len());
        assert!(
            sp.iter().all(|t| !t.title.eq_ignore_ascii_case("Паруса") && !t.title.eq_ignore_ascii_case("Credo")),
            "Просочились старые треки 2019 года в Новинки!"
        );

        let sc = wave_soundcloud(&seeds, &[], None, None, Some("Новинки"), None, Some("Русский"), None, &empty)
            .expect("SC Novinki Rus");
        println!("=== SC Новинки + Русский ({}) ===", sc.len());
        for t in sc.iter().take(6) {
            println!("  SC: {} - {}", t.artist, t.title);
        }
        assert!(sc.len() >= 8, "Слишком мало новинок SC: {}", sc.len());
    }

    #[test]
    fn wave_english_filter_blocks_russian_latin_and_french_tracks() {
        // Русские артисты с латинскими никами и транслитом НИКОГДА не должны проходить в «Английский»
        let blocked_in_english = [
            ("Серега Пират", "Почему ты еще не фанат"),
            ("Serega Pirat", "Why"),
            ("Serega Pirat", "Moi Baik"),
            ("PHARAOH", "Smart"),
            ("FACE", "Forever Young"),
            ("kizaru", "Deja Vu"),
            ("Big Baby Tape", "Gimme The Loot"),
            ("shadowraze", "astral step"),
            ("zxcursed", "new era"),
            ("Miyagi & Andy Panda", "Minor"),
            ("Gazo", "C'est pas la meme"),
            ("Ninho", "La vie avec nous"),
        ];
        for (artist, title) in blocked_in_english {
            assert!(
                !matches_wave_language_filter(title, artist, Some("Английский"), false),
                "Трек '{}' — '{}' НЕ должен проходить фильтр «Английский»!",
                artist,
                title
            );
            assert!(
                !matches_wave_language_filter(title, artist, Some("english"), false),
                "Трек '{}' — '{}' НЕ должен проходить фильтр 'english'!",
                artist,
                title
            );
        }

        // Настоящие англоязычные треки должны проходить без ложных срабатываний
        let allowed_in_english = [
            ("Travis Scott", "SICKO MODE"),
            ("The Weeknd", "Blinding Lights"),
            ("Linkin Park", "Numb"),
            ("Playboi Carti", "Sky"),
            ("Daft Punk", "Instant Crush"),
            ("Kendrick Lamar", "HUMBLE."),
            ("Billie Eilish", "bad guy"),
        ];
        for (artist, title) in allowed_in_english {
            assert!(
                matches_wave_language_filter(title, artist, Some("Английский"), false),
                "Английский трек '{}' — '{}' был ошибочно заблокирован!",
                artist,
                title
            );
        }
    }

    #[test]
    fn wave_variant_and_queries_respect_acoustic_instrumental_and_combined_filters() {
        // «Без слов» и «Акустика» не должны вырезаться фильтром вариантов
        assert!(!has_unwanted_wave_variant("Midnight Beats (Instrumental)", true, false));
        assert!(has_unwanted_wave_variant("Midnight Beats (Instrumental)", false, false));
        assert!(!has_unwanted_wave_variant("Song (Acoustic)", false, true));
        assert!(has_unwanted_wave_variant("Song (Acoustic)", false, false));
        assert!(has_unwanted_wave_variant("Track (slowed + reverb)", true, true));

        // Комбинированные фильтры должны стоять на 0-м индексе, чтобы не обрезаться .take(2/3)
        let q = build_wave_playlist_queries(
            Some("Грустное"),
            Some("Ночью"),
            Some("Новинки"),
            Some("Рок"),
            Some("Английский"),
        );
        assert!(!q.is_empty());
        let first = q[0].0.to_lowercase();
        assert!(first.contains("sad") && first.contains("rock") && first.contains("late night"));

        // Русский + Лоу-фай должен давать русский запрос
        let q_ru_lofi = build_wave_playlist_queries(None, None, None, Some("Лоу-фай"), Some("Русский"));
        assert!(q_ru_lofi.iter().any(|(s, _)| text_has_cyrillic(s)));

        // Омоглифы смешанной кириллицы/латиницы (как у dabbackwood — "kаk феназепаm")
        assert_eq!(
            providers::fold_mixed_script_homoglyphs("kаk феназепаm"),
            "как феназепам"
        );
        // Чисто английские слова не трогаем
        assert_eq!(
            providers::fold_mixed_script_homoglyphs("Heart to Heart"),
            "heart to heart"
        );
    }

    #[test]
    fn blend_favorites_respects_language_and_targeted_style_cap() {
        let wave: Vec<TrackItem> = (0..18)
            .map(|i| make_test_track(&format!("sp-{}", i), &format!("US Artist {}", i), &format!("Track {}", i), "spotify"))
            .collect();
        let favs = vec![
            make_test_track("sp-rus1", "Serega Pirat", "Why", "spotify"),
            make_test_track("sp-rus2", "PHARAOH", "Smart", "spotify"),
            make_test_track("sp-eng1", "The Weeknd", "Starboy", "spotify"),
            make_test_track("sp-eng2", "Travis Scott", "Goosebumps", "spotify"),
            make_test_track("sp-eng3", "Drake", "God's Plan", "spotify"),
            make_test_track("sp-eng4", "Post Malone", "Circles", "spotify"),
        ];
        let empty = HashSet::new();
        let blended = blend_favorites_into_wave(
            wave,
            favs,
            Some("Грустное"),
            None,
            None,
            Some("Рок"),
            Some("Английский"),
            &empty,
        );
        // Ни одного русского артиста на латинице
        assert!(!blended.iter().any(|t| t.artist.contains("Serega") || t.artist.contains("PHARAOH")));
        // При выбранном жанре+настроении (не «Любимое») вплетается максимум 2 избранных трека
        let injected = blended.iter().filter(|t| t.id.starts_with("sp-eng")).count();
        assert!(injected <= 2, "Слишком много избранных в целевой волне: {}", injected);
    }

    #[test]
    #[ignore]
    fn live_wave_english_with_russian_seeds_has_zero_russian_leaks() {
        let russian_seeds = vec![
            "Серега Пират".to_string(),
            "Serega Pirat".to_string(),
            "FACE".to_string(),
            "PHARAOH".to_string(),
            "kizaru".to_string(),
            "Платина".to_string(),
        ];
        let empty = HashSet::new();
        let sp = wave_spotify(&russian_seeds, None, None, None, None, Some("Английский"), &empty)
            .expect("SP English wave");
        println!("=== LIVE SP Английский ({}) ===", sp.len());
        for t in sp.iter().take(8) {
            println!("  SP: {} - {}", t.artist, t.title);
        }
        assert!(sp.len() >= 10, "Мало треков SP Английский: {}", sp.len());
        for t in &sp {
            assert!(
                !is_likely_russian_track(&t.title, &t.artist),
                "УТЕЧКА русского трека в SP Английский: {} - {}",
                t.artist,
                t.title
            );
        }

        let sc = wave_soundcloud(&russian_seeds, &[], None, None, None, None, Some("Английский"), None, &empty)
            .expect("SC English wave");
        println!("=== LIVE SC Английский ({}) ===", sc.len());
        for t in sc.iter().take(8) {
            println!("  SC: {} - {}", t.artist, t.title);
        }
        assert!(sc.len() >= 10, "Мало треков SC Английский: {}", sc.len());
        for t in &sc {
            assert!(
                !is_likely_russian_track(&t.title, &t.artist),
                "УТЕЧКА русского трека в SC Английский: {} - {}",
                t.artist,
                t.title
            );
        }
    }

    fn run_100_track_wave_session(
        label: &str,
        seeds: &[String],
        mood: Option<&str>,
        activity: Option<&str>,
        character: Option<&str>,
        genre: Option<&str>,
        language: Option<&str>,
    ) {
        providers::clear_wave_memory_all();
        let mut exclude_ids: HashSet<String> = HashSet::new();
        let mut seen_meta: HashSet<String> = HashSet::new();
        let mut all_tracks: Vec<(String, TrackItem)> = Vec::new();
        let mut duplicate_count = 0usize;
        let mut batch_times_ms: Vec<u128> = Vec::new();
        let mut errors: Vec<String> = Vec::new();

        for round in 1..=6 {
            if all_tracks.len() >= 100 {
                break;
            }
            let t0 = std::time::Instant::now();
            let sp_res = wave_spotify(seeds, mood, activity, character, genre, language, &exclude_ids);
            let sc_res = wave_soundcloud(seeds, &[], mood, activity, character, genre, language, None, &exclude_ids);
            let elapsed = t0.elapsed().as_millis();
            batch_times_ms.push(elapsed);

            let mut round_added = 0usize;
            for (src, res) in [("SP", sp_res), ("SC", sc_res)] {
                match res {
                    Ok(list) => {
                        for tr in list {
                            if all_tracks.len() >= 100 {
                                break;
                            }
                            let mk = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
                            if !mk.is_empty() && !seen_meta.insert(mk) {
                                duplicate_count += 1;
                                continue;
                            }
                            exclude_ids.insert(tr.id.clone());
                            providers::record_external_wave_seen(&[tr.clone()]);
                            all_tracks.push((src.to_string(), tr));
                            round_added += 1;
                        }
                    }
                    Err(e) => errors.push(format!("R{} {}: {}", round, src, e)),
                }
            }
            println!(
                "[{}] Round {}: +{} tracks (total={}) in {}ms",
                label,
                round,
                round_added,
                all_tracks.len(),
                elapsed
            );
            if round_added == 0 {
                break;
            }
        }

        let sp_count = all_tracks.iter().filter(|(s, _)| s == "SP").count();
        let sc_count = all_tracks.iter().filter(|(s, _)| s == "SC").count();
        let avg_ms = if batch_times_ms.is_empty() {
            0
        } else {
            batch_times_ms.iter().sum::<u128>() / batch_times_ms.len() as u128
        };
        println!(
            "=== SUMMARY [{}] total={} (SP={}, SC={}) dups={} avg_batch={}ms errors={} ===",
            label,
            all_tracks.len(),
            sp_count,
            sc_count,
            duplicate_count,
            avg_ms,
            errors.len()
        );
        for e in &errors {
            println!("  ERR: {}", e);
        }
        for (idx, (src, tr)) in all_tracks.iter().enumerate() {
            println!(
                "  {:03}. [{}] {} — {} ({}s)",
                idx + 1,
                src,
                tr.artist,
                tr.title,
                tr.duration_seconds
            );
        }
    }

    #[test]
    #[ignore]
    fn stress_wave_session_1_english_100() {
        let seeds = vec![
            "Серега Пират".to_string(),
            "ICEGERGERT".to_string(),
            "FACE".to_string(),
            "PHARAOH".to_string(),
            "kizaru".to_string(),
            "Платина".to_string(),
        ];
        run_100_track_wave_session("S1:Английский", &seeds, None, None, None, None, Some("Английский"));
    }

    #[test]
    #[ignore]
    fn stress_wave_session_2_russian_hiphop_100() {
        let seeds = vec![
            "FACE".to_string(),
            "Платина".to_string(),
            "OG Buda".to_string(),
            "kizaru".to_string(),
        ];
        run_100_track_wave_session("S2:Русский+Хип-хоп", &seeds, None, None, None, Some("Хип-хоп"), Some("Русский"));
    }

    #[test]
    #[ignore]
    fn stress_wave_session_3_novinki_100() {
        let seeds = vec!["The Weeknd".to_string(), "Travis Scott".to_string(), "FACE".to_string()];
        run_100_track_wave_session("S3:Новинки+Английский", &seeds, None, None, Some("Новинки"), None, Some("Английский"));
    }

    #[test]
    #[ignore]
    fn stress_wave_session_4_instrumental_100() {
        let seeds = vec!["FACE".to_string(), "Платина".to_string()];
        run_100_track_wave_session("S4:Без слов+Лоу-фай", &seeds, Some("Спокойное"), Some("Для кода"), None, Some("Лоу-фай"), Some("Без слов"));
    }
