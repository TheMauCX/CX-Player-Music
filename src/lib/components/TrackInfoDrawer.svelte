<script lang="ts">
  import type {
    ArtistRole,
    LinkPlatform,
    TrackArtist,
    TrackDetail,
    TrackLink,
    TrackPatch,
  } from '../ipc/types';
  import { libraryStore } from '../stores';
  import StarRating from './StarRating.svelte';
  import {
    coverSrc,
    detectLinkPlatform,
    openExternalUrl,
    trackGet,
    trackSetCover,
    trackSetLinks,
    trackUpdate,
  } from '../ipc';
  import { untrack } from 'svelte';
  import { playerStore } from '../stores';
  import NeuButton from './NeuButton.svelte';
  import NeuIconButton from './NeuIconButton.svelte';
  import Icon, { type IconName } from './Icon.svelte';

  interface Props {
    open: boolean;
    trackId: number | null;
    onClose: () => void;
    onSaved?: (updated: TrackDetail) => void;
  }

  let { open, trackId, onClose, onSaved }: Props = $props();

  // Estados de carga y feedback
  let isLoading = $state(false);
  let isSaving = $state(false);
  let loadError = $state<string | null>(null);
  let saveError = $state<string | null>(null);
  let linkInputError = $state<string | null>(null);

  // Detalle original de la pista
  let originalDetail = $state<TrackDetail | null>(null);

  // Campos de metadatos editables
  let title = $state('');
  let artist = $state('');
  let album = $state('');
  let albumArtist = $state('');
  let year = $state<number | null>(null);
  let genre = $state('');
  let notes = $state('');
  let customTags = $state<string[]>([]);
  let newTagInput = $state('');
  let replaygainDb = $state<number | null>(null);

  // WP45: valoración, etiquetas de ordenación y artistas/géneros normalizados (solo lectura)
  let rating = $state<number | null>(null);
  let titleSort = $state('');
  let artistSort = $state('');
  let albumSort = $state('');
  let albumArtistSort = $state('');
  let trackArtists = $state<TrackArtist[]>([]);
  let trackGenres = $state<string[]>([]);

  const ARTIST_ROLE_LABELS: Record<ArtistRole, string> = {
    main: 'Principal',
    feat: 'Invitado (feat.)',
    album: 'Artista del álbum',
  };
  const ARTIST_ROLES: ArtistRole[] = ['main', 'feat', 'album'];

  // Portada
  let currentArtworkPath = $state<string | null>(null);
  let newCoverB64 = $state<string | null>(null);
  let newCoverPreview = $state<string | null>(null);
  let isDraggingOver = $state(false);

  // Gestión de enlaces
  let links = $state<TrackLink[]>([]);
  let newLinkUrl = $state('');
  let newLinkPlatform = $state<TrackLink['platform']>('other');

  // Casilla de escritura en archivo
  let writeToFile = $state(false);

  // WP46: preset de ecualizador propio de la pista (se aplica al instante, sin "Guardar cambios")
  let trackEqPresetId = $state<number | null>(null);
  let eqPresetError = $state<string | null>(null);

  $effect(() => {
    if (open && trackId !== null) {
      untrack(() => {
        if (playerStore.eqPresets.length === 0) {
          void playerStore.loadEqPresets().catch(() => {
            // Sin backend: la lista queda vacía.
          });
        }
      });
    }
  });

  async function handleTrackEqPresetChange(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    if (trackId === null) return;
    const next = select.value === '' ? null : Number(select.value);
    eqPresetError = null;
    try {
      await playerStore.setTrackEqPreset(trackId, next);
      trackEqPresetId = next;
    } catch (err) {
      eqPresetError = (err as Error)?.message || 'No se pudo asignar el preset de ecualizador';
      select.value = trackEqPresetId === null ? '' : String(trackEqPresetId);
    }
  }

  const PLATFORMS: { id: LinkPlatform | 'apple-music'; label: string }[] = [
    { id: 'youtube', label: 'YouTube' },
    { id: 'soundcloud', label: 'SoundCloud' },
    { id: 'bandcamp', label: 'Bandcamp' },
    { id: 'spotify', label: 'Spotify' },
    { id: 'apple-music', label: 'Apple Music' },
    { id: 'other', label: 'Otro' },
  ];

  // Carga reactiva de los datos de la pista al abrir el drawer
  $effect(() => {
    if (open && trackId !== null) {
      isLoading = true;
      loadError = null;
      saveError = null;
      linkInputError = null;
      newCoverB64 = null;
      newCoverPreview = null;
      newLinkUrl = '';
      newLinkPlatform = 'other';
      newTagInput = '';
      writeToFile = false;

      void trackGet(trackId)
        .then((detail) => {
          originalDetail = detail;
          title = detail.title ?? '';
          artist = detail.artist ?? '';
          album = detail.album ?? '';
          albumArtist = detail.albumArtist ?? '';
          year = detail.year;
          genre = detail.genre ?? '';
          currentArtworkPath = detail.artworkPath;
          links = (detail.links ?? []).map((l) => ({ ...l }));
          notes = detail.notes ?? '';
          customTags = Array.isArray(detail.customTags) ? [...detail.customTags] : [];
          replaygainDb = detail.replaygainDb ?? null;
          trackEqPresetId = detail.eqPresetId ?? null;
          eqPresetError = null;
          rating = libraryStore.ratingFor(detail.id, detail.rating);
          titleSort = detail.titleSort ?? '';
          artistSort = detail.artistSort ?? '';
          albumSort = detail.albumSort ?? '';
          albumArtistSort = detail.albumArtistSort ?? '';
          trackArtists = (detail.artists ?? []).map((a) => ({ ...a }));
          trackGenres = [...(detail.genres ?? [])];
          isLoading = false;
        })
        .catch((err) => {
          loadError = (err as Error)?.message || 'Error cargando la pista';
          isLoading = false;
        });
    } else {
      originalDetail = null;
    }
  });

  function resolvePlatformIcon(platform: string, url: string): IconName {
    const normalized = platform.trim().toLowerCase();
    if (normalized === 'youtube') return 'youtube';
    if (normalized === 'soundcloud') return 'soundcloud';
    if (normalized === 'spotify') return 'spotify';
    if (normalized === 'bandcamp') return 'bandcamp';
    if (
      normalized === 'apple-music' ||
      normalized === 'apple_music' ||
      normalized === 'applemusic' ||
      normalized === 'apple'
    ) {
      return 'apple-music';
    }

    try {
      const host = new URL(url).hostname.toLowerCase();
      if (
        host === 'youtu.be' ||
        host.endsWith('.youtu.be') ||
        host === 'youtube.com' ||
        host.endsWith('.youtube.com')
      ) {
        return 'youtube';
      }
      if (host === 'soundcloud.com' || host.endsWith('.soundcloud.com') || host === 'snd.sc') {
        return 'soundcloud';
      }
      if (host === 'spotify.com' || host.endsWith('.spotify.com') || host === 'spoti.fi') {
        return 'spotify';
      }
      if (host === 'bandcamp.com' || host.endsWith('.bandcamp.com')) {
        return 'bandcamp';
      }
      if (host === 'music.apple.com' || host === 'itunes.apple.com') {
        return 'apple-music';
      }
    } catch {
      // URL inválida: usar respaldo genérico
    }

    return 'external-link';
  }

  function detectPlatformForInput(url: string): TrackLink['platform'] {
    const detected = detectLinkPlatform(url);
    if (detected !== 'other') return detected;
    const icon = resolvePlatformIcon('other', url);
    return icon === 'apple-music' ? 'apple-music' : 'other';
  }

  function formatPlatformName(platform: string, url = ''): string {
    const icon = resolvePlatformIcon(platform, url);
    if (icon !== 'external-link') {
      const matched = PLATFORMS.find((p) => p.id === icon);
      if (matched) return matched.label;
    }
    const found = PLATFORMS.find((p) => p.id === platform.toLowerCase());
    if (found) return found.label;
    return platform.charAt(0).toUpperCase() + platform.slice(1);
  }

  // Detección automática de plataforma al teclear URL
  function handleLinkUrlInput(e: Event) {
    const input = e.target as HTMLInputElement;
    newLinkUrl = input.value;
    linkInputError = null;
    if (input.value.trim()) {
      newLinkPlatform = detectPlatformForInput(input.value);
    }
  }

  function handleAddLink() {
    const trimmed = newLinkUrl.trim();
    if (!trimmed) {
      linkInputError = 'Introduce una URL';
      return;
    }
    if (!trimmed.startsWith('https://') && !trimmed.startsWith('http://')) {
      linkInputError = 'La URL debe comenzar por https:// o http://';
      return;
    }
    try {
      new URL(trimmed);
    } catch {
      linkInputError = 'La URL introducida no es válida';
      return;
    }

    const platformToUse = newLinkPlatform || detectPlatformForInput(trimmed);
    links = [
      ...links,
      {
        platform: platformToUse,
        url: trimmed,
      },
    ];
    newLinkUrl = '';
    newLinkPlatform = 'other';
    linkInputError = null;
  }

  function handleRemoveLink(index: number) {
    links = links.filter((_, i) => i !== index);
  }

  function handleAddTag() {
    const trimmed = newTagInput.trim();
    if (trimmed && !customTags.includes(trimmed)) {
      customTags = [...customTags, trimmed];
    }
    newTagInput = '';
  }

  function handleRemoveTag(tagToRemove: string) {
    customTags = customTags.filter((t) => t !== tagToRemove);
  }

  async function handleOpenExternalLink(url: string) {
    try {
      await openExternalUrl(url);
    } catch (err) {
      alert((err as Error).message);
    }
  }

  // Procesamiento de imagen seleccionada, arrastrada o pegada
  function processCoverFile(file: File) {
    if (!file.type.startsWith('image/')) {
      saveError = 'El archivo seleccionado no es una imagen válida';
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      const res = reader.result as string;
      newCoverPreview = res;
      newCoverB64 = res;
      saveError = null;
    };
    reader.onerror = () => {
      saveError = 'Error leyendo el archivo de imagen';
    };
    reader.readAsDataURL(file);
  }

  function handleFileInput(e: Event) {
    const input = e.target as HTMLInputElement;
    if (input.files && input.files[0]) {
      processCoverFile(input.files[0]);
    }
  }

  function handleDragOver(e: DragEvent) {
    e.preventDefault();
    isDraggingOver = true;
  }

  function handleDragLeave(e: DragEvent) {
    e.preventDefault();
    isDraggingOver = false;
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    isDraggingOver = false;
    if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files[0]) {
      processCoverFile(e.dataTransfer.files[0]);
    }
  }

  function handlePaste(e: ClipboardEvent) {
    if (e.clipboardData && e.clipboardData.items) {
      for (const item of Array.from(e.clipboardData.items)) {
        if (item.type.startsWith('image/')) {
          const file = item.getAsFile();
          if (file) {
            e.preventDefault();
            processCoverFile(file);
            break;
          }
        }
      }
    }
  }

  async function handleSave() {
    if (!originalDetail || trackId === null) return;
    isSaving = true;
    saveError = null;

    try {
      const patch: TrackPatch = {
        title: title.trim() || null,
        artist: artist.trim() || null,
        album: album.trim() || null,
        albumArtist: albumArtist.trim() || null,
        year: year !== null && !isNaN(year) && year > 0 ? Number(year) : null,
        genre: genre.trim() || null,
        notes: notes.trim() || null,
        customTags: customTags,
        replaygainDb: replaygainDb !== null && !isNaN(replaygainDb) ? Number(replaygainDb) : null,
      };

      // Etiquetas de ordenación (v3): solo se envían las modificadas; `null` borra la etiqueta.
      const sortFields = [
        ['titleSort', titleSort, originalDetail.titleSort],
        ['artistSort', artistSort, originalDetail.artistSort],
        ['albumSort', albumSort, originalDetail.albumSort],
        ['albumArtistSort', albumArtistSort, originalDetail.albumArtistSort],
      ] as const;
      for (const [field, current, original] of sortFields) {
        const next = current.trim();
        if (next !== (original ?? '')) patch[field] = next || null;
      }

      // 1. Guardar metadatos
      let updated = await trackUpdate(trackId, patch, writeToFile);

      // 2. Guardar portada si hubo una nueva imagen
      if (newCoverB64) {
        updated = await trackSetCover(trackId, {
          imageBytesB64: newCoverB64,
          writeToFile,
        });
      }

      // 3. Guardar enlaces externos
      updated = await trackSetLinks(trackId, links, writeToFile);

      // 4. Valoración (v3): `track_set_rating` admite `null` para quitarla
      const originalRating = libraryStore.ratingFor(originalDetail.id, originalDetail.rating);
      if (rating !== originalRating) {
        await libraryStore.setRating(trackId, rating);
        updated = { ...updated, rating };
      }

      isSaving = false;
      onSaved?.(updated);
      onClose();
    } catch (err) {
      saveError = (err as Error)?.message || 'Error guardando los cambios';
      isSaving = false;
    }
  }

  function handleOverlayKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      onClose();
    }
  }

  const isDriveRoot = $derived(originalDetail?.rootKind === 'drive');
</script>

<svelte:window onpaste={open ? handlePaste : undefined} />

{#if open}
  <div
    class="track-info-overlay"
    role="presentation"
    onclick={onClose}
    onkeydown={handleOverlayKeyDown}
  >
    <div
      class="track-info-panel"
      role="dialog"
      aria-modal="true"
      aria-label="Editor de información de la pista"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleOverlayKeyDown}
    >
      <!-- Cabecera -->
      <header class="drawer-header">
        <div class="header-title-box">
          <Icon name="music" size={18} />
          <h2 class="drawer-title">Información de la pista</h2>
        </div>
        <NeuIconButton size="sm" ariaLabel="Cerrar panel de información" onclick={onClose}>
          <Icon name="close" size={16} />
        </NeuIconButton>
      </header>

      {#if isLoading}
        <div class="drawer-loading-state">
          <span class="loading-text">Cargando metadatos…</span>
        </div>
      {:else if loadError}
        <div class="drawer-error-state" role="alert">
          <Icon name="alert-triangle" size={24} />
          <p class="error-text">{loadError}</p>
          <NeuButton variant="default" size="sm" onclick={onClose}>Cerrar</NeuButton>
        </div>
      {:else}
        <!-- Contenido desplazable del editor -->
        <div class="drawer-content">
          <!-- Sección 1: Portada (archivo, drag & drop, paste) -->
          <section class="section-box">
            <span class="section-label">Portada de la pista</span>
            <div
              class="cover-dropzone"
              class:is-dragging={isDraggingOver}
              ondragover={handleDragOver}
              ondragleave={handleDragLeave}
              ondrop={handleDrop}
              role="region"
              aria-label="Zona interactiva de portada"
            >
              <div class="cover-thumb-frame">
                {#if newCoverPreview}
                  <img src={newCoverPreview} alt="Nueva portada" class="cover-image" />
                {:else if currentArtworkPath}
                  <img
                    src={coverSrc(currentArtworkPath) ?? currentArtworkPath}
                    alt="Portada actual"
                    class="cover-image"
                  />
                {:else}
                  <div class="cover-placeholder">
                    <Icon name="music" size={36} />
                    <span class="cover-placeholder-text">Sin portada</span>
                  </div>
                {/if}
              </div>

              <div class="cover-details">
                <label class="file-picker-label">
                  <input type="file" accept="image/*" class="sr-only" onchange={handleFileInput} />
                  <span class="neu-picker-trigger">
                    <Icon name="folder" size={14} />
                    <span>Seleccionar imagen…</span>
                  </span>
                </label>
                <p class="cover-hint">Arrastra un archivo de imagen o pégala con Ctrl+V.</p>
                {#if newCoverPreview}
                  <span class="cover-modified-badge">Nueva imagen seleccionada</span>
                {/if}
              </div>
            </div>
          </section>

          <!-- Sección 2: Metadatos estándar -->
          <section class="section-box">
            <span class="section-label">Metadatos de la canción</span>
            <div class="fields-grid">
              <!-- Título -->
              <div class="form-group">
                <label for="track-title-input" class="field-label">Título</label>
                <input
                  id="track-title-input"
                  type="text"
                  class="neu-input"
                  bind:value={title}
                  placeholder="Título de la pista"
                />
              </div>

              <!-- Artista -->
              <div class="form-group">
                <label for="track-artist-input" class="field-label">Artista</label>
                <input
                  id="track-artist-input"
                  type="text"
                  class="neu-input"
                  bind:value={artist}
                  placeholder="Artista intérprete"
                />
              </div>

              <!-- Álbum -->
              <div class="form-group">
                <label for="track-album-input" class="field-label">Álbum</label>
                <input
                  id="track-album-input"
                  type="text"
                  class="neu-input"
                  bind:value={album}
                  placeholder="Nombre del álbum"
                />
              </div>

              <!-- Artista del Álbum -->
              <div class="form-group">
                <label for="track-album-artist-input" class="field-label">Artista del álbum</label>
                <input
                  id="track-album-artist-input"
                  type="text"
                  class="neu-input"
                  bind:value={albumArtist}
                  placeholder="Artista principal del álbum"
                />
              </div>

              <!-- Año y Género -->
              <div class="row-two-cols">
                <div class="form-group col-year">
                  <label for="track-year-input" class="field-label">Año</label>
                  <input
                    id="track-year-input"
                    type="number"
                    min="1900"
                    max="2099"
                    class="neu-input mono-tabular"
                    bind:value={year}
                    placeholder="2025"
                  />
                </div>

                <div class="form-group col-genre">
                  <label for="track-genre-input" class="field-label">Género</label>
                  <input
                    id="track-genre-input"
                    type="text"
                    class="neu-input"
                    bind:value={genre}
                    placeholder="Género musical"
                  />
                </div>
              </div>

              <!-- ReplayGain -->
              <div class="form-group">
                <label for="track-replaygain-input" class="field-label"> ReplayGain (dB) </label>
                <input
                  id="track-replaygain-input"
                  type="number"
                  step="0.1"
                  class="neu-input mono-tabular"
                  bind:value={replaygainDb}
                  placeholder="Ej. -2.5"
                />
              </div>
            </div>
          </section>

          <!-- Sección WP45: valoración, etiquetas de ordenación y artistas/géneros -->
          <section class="section-box" data-section="rating-sort">
            <span class="section-label">Valoración y ordenación</span>

            <div class="form-group">
              <span class="field-label" id="track-rating-label">Valoración</span>
              <div class="rating-row">
                <StarRating
                  value={rating}
                  size={24}
                  label="Valoración de la pista"
                  onChange={(v) => (rating = v)}
                />
                <span class="rating-readout mono-tabular">
                  {rating ? `${rating} / 5` : 'Sin valorar'}
                </span>
              </div>
              <span class="field-hint-text"
                >Teclas 1–5 para valorar y 0 para quitar la valoración.</span
              >
            </div>

            <div class="fields-grid">
              <div class="form-group">
                <label for="track-title-sort-input" class="field-label">Título (ordenación)</label>
                <input
                  id="track-title-sort-input"
                  type="text"
                  class="neu-input"
                  bind:value={titleSort}
                  placeholder="Por defecto, el título"
                />
              </div>
              <div class="form-group">
                <label for="track-artist-sort-input" class="field-label">
                  Artista (ordenación)
                </label>
                <input
                  id="track-artist-sort-input"
                  type="text"
                  class="neu-input"
                  bind:value={artistSort}
                  placeholder="Ej. Beatles, The"
                />
              </div>
              <div class="form-group">
                <label for="track-album-sort-input" class="field-label">Álbum (ordenación)</label>
                <input
                  id="track-album-sort-input"
                  type="text"
                  class="neu-input"
                  bind:value={albumSort}
                  placeholder="Por defecto, el álbum"
                />
              </div>
              <div class="form-group">
                <label for="track-album-artist-sort-input" class="field-label">
                  Artista del álbum (ordenación)
                </label>
                <input
                  id="track-album-artist-sort-input"
                  type="text"
                  class="neu-input"
                  bind:value={albumArtistSort}
                  placeholder="Por defecto, el artista del álbum"
                />
              </div>
            </div>

            <div class="form-group">
              <span class="field-label">Artistas por rol (solo lectura)</span>
              {#if trackArtists.length === 0}
                <span class="no-tags-hint">Sin artistas normalizados para esta pista.</span>
              {:else}
                <div class="roles-list">
                  {#each ARTIST_ROLES as role (role)}
                    {@const names = trackArtists.filter((a) => a.role === role)}
                    {#if names.length > 0}
                      <div class="role-group">
                        <span class="role-label">{ARTIST_ROLE_LABELS[role]}</span>
                        <div class="readonly-chips">
                          {#each names as a, i (`${role}-${i}-${a.name}`)}
                            <span class="readonly-chip">{a.name}</span>
                          {/each}
                        </div>
                      </div>
                    {/if}
                  {/each}
                </div>
              {/if}
            </div>

            <div class="form-group">
              <span class="field-label">Géneros normalizados (solo lectura)</span>
              {#if trackGenres.length === 0}
                <span class="no-tags-hint">Sin géneros normalizados para esta pista.</span>
              {:else}
                <div class="readonly-chips">
                  {#each trackGenres as g (g)}
                    <span class="readonly-chip">{g}</span>
                  {/each}
                </div>
              {/if}
            </div>
          </section>

          <!-- Sección: Etiquetas libres y notas -->
          <section class="section-box">
            <span class="section-label">Etiquetas libres y notas</span>

            <!-- Chips de etiquetas personalizadas -->
            <div class="form-group">
              <label for="track-tags-input" class="field-label">Etiquetas personalizadas</label>
              <div class="tags-editor">
                <div class="tags-chips-list">
                  {#each customTags as tag (tag)}
                    <span class="tag-chip">
                      <Icon name="tag" size={12} />
                      <span class="tag-text">{tag}</span>
                      <button
                        type="button"
                        class="remove-tag-btn"
                        onclick={() => handleRemoveTag(tag)}
                        aria-label="Eliminar etiqueta {tag}"
                        title="Eliminar etiqueta"
                      >
                        <Icon name="close" size={10} />
                      </button>
                    </span>
                  {/each}
                  {#if customTags.length === 0}
                    <span class="no-tags-hint">Sin etiquetas personalizadas asignadas</span>
                  {/if}
                </div>

                <div class="new-tag-row">
                  <input
                    id="track-tags-input"
                    type="text"
                    class="neu-input flex-1"
                    placeholder="Escribe una etiqueta y pulsa Enter o Añadir…"
                    bind:value={newTagInput}
                    onkeydown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        handleAddTag();
                      }
                    }}
                    aria-label="Nueva etiqueta personalizada"
                  />
                  <NeuButton
                    variant="default"
                    size="sm"
                    onclick={handleAddTag}
                    disabled={!newTagInput.trim()}
                    ariaLabel="Añadir etiqueta"
                  >
                    <Icon name="plus" size={13} />
                    <span>Añadir</span>
                  </NeuButton>
                </div>
              </div>
            </div>

            <!-- Textarea de Notas -->
            <div class="form-group notes-group">
              <label for="track-notes-input" class="field-label">Notas de la pista</label>
              <textarea
                id="track-notes-input"
                class="neu-textarea"
                rows="3"
                placeholder="Notas personales o comentarios sobre la pista…"
                bind:value={notes}
                aria-label="Notas personales de la pista"
              ></textarea>
            </div>
          </section>

          <!-- Sección 3: Enlaces externos y perfiles -->
          <section class="section-box">
            <span class="section-label">Enlaces externos y plataformas</span>
            <div class="links-manager">
              <!-- Añadir nuevo enlace -->
              <div class="new-link-row">
                <input
                  type="url"
                  class="neu-input flex-1"
                  placeholder="https://youtube.com/watch?v=..."
                  value={newLinkUrl}
                  oninput={handleLinkUrlInput}
                  aria-label="URL del enlace externo"
                />
                <select
                  class="neu-select"
                  bind:value={newLinkPlatform}
                  aria-label="Plataforma del enlace"
                >
                  {#each PLATFORMS as p}
                    <option value={p.id}>{p.label}</option>
                  {/each}
                </select>
                <NeuButton
                  variant="default"
                  size="sm"
                  onclick={handleAddLink}
                  ariaLabel="Añadir enlace"
                >
                  <span>Añadir</span>
                </NeuButton>
              </div>

              {#if linkInputError}
                <div class="field-error-msg" role="alert">
                  <Icon name="alert-triangle" size={13} />
                  <span>{linkInputError}</span>
                </div>
              {/if}

              <!-- Lista de enlaces guardados -->
              <div class="links-list" role="list">
                {#if links.length === 0}
                  <p class="no-links-text">Sin enlaces registrados para esta pista.</p>
                {:else}
                  {#each links as link, i (i)}
                    <div class="link-entry-card" role="listitem">
                      <span class="platform-chip">
                        <Icon name={resolvePlatformIcon(link.platform, link.url)} size={13} />
                        <span>{formatPlatformName(link.platform, link.url)}</span>
                      </span>
                      <span class="link-url-text" title={link.url}>{link.url}</span>
                      <div class="link-actions">
                        <NeuIconButton
                          size="sm"
                          ariaLabel="Abrir enlace externo"
                          onclick={() => handleOpenExternalLink(link.url)}
                        >
                          <Icon name="external-link" size={14} />
                        </NeuIconButton>
                        <NeuIconButton
                          size="sm"
                          ariaLabel="Eliminar enlace"
                          onclick={() => handleRemoveLink(i)}
                        >
                          <Icon name="trash" size={14} />
                        </NeuIconButton>
                      </div>
                    </div>
                  {/each}
                {/if}
              </div>
            </div>
          </section>

          <!-- Sección 4: Casilla "Escribir también en el archivo" -->
          <section class="section-box write-file-section">
            <label class="checkbox-row" for="write-to-file-toggle">
              <input
                id="write-to-file-toggle"
                type="checkbox"
                class="neu-checkbox"
                bind:checked={writeToFile}
              />
              <span class="checkbox-label">Escribir también en el archivo</span>
            </label>

            <!-- Aviso explícito si la pista pertenece a Google Drive (§WP12) -->
            {#if isDriveRoot && writeToFile}
              <div class="drive-sync-warning" role="alert">
                <Icon name="alert-triangle" size={16} />
                <span class="warning-text">
                  Aviso: Al modificar el archivo en Google Drive, la aplicación de escritorio de
                  Google Drive volverá a subir el archivo modificado a la nube.
                </span>
              </div>
            {/if}
          </section>

          <!-- WP46: preset de ecualizador por pista (bloque autocontenido) -->
          <section class="section-box eq-track-section">
            <label class="section-label" for="track-eq-preset-select">
              Preset de ecualizador de la pista
            </label>
            <select
              id="track-eq-preset-select"
              class="neu-select"
              value={trackEqPresetId === null ? '' : String(trackEqPresetId)}
              onchange={handleTrackEqPresetChange}
            >
              <option value="">Automático (ecualizador global)</option>
              {#each playerStore.eqPresets as preset (preset.id)}
                <option value={String(preset.id)}>{preset.name}</option>
              {/each}
            </select>
            <span class="eq-track-hint">
              Se aplica al instante cuando suena esta pista (si la opción está activada en Ajustes).
            </span>
            {#if eqPresetError}
              <div class="field-error-msg" role="alert">
                <Icon name="alert-triangle" size={13} />
                <span>{eqPresetError}</span>
              </div>
            {/if}
          </section>

          {#if saveError}
            <div class="save-error-banner" role="alert">
              <Icon name="alert-triangle" size={16} />
              <span>{saveError}</span>
            </div>
          {/if}
        </div>

        <!-- Barra inferior de acciones (Guardar / Cancelar) -->
        <footer class="drawer-footer">
          <NeuButton variant="default" size="sm" onclick={onClose} disabled={isSaving}>
            Cancelar
          </NeuButton>
          <NeuButton variant="accent" size="sm" onclick={handleSave} disabled={isSaving}>
            {#if isSaving}
              <span>Guardando…</span>
            {:else}
              <Icon name="check" size={14} />
              <span>Guardar cambios</span>
            {/if}
          </NeuButton>
        </footer>
      {/if}
    </div>
  </div>
{/if}

<style>
  .track-info-overlay {
    position: fixed;
    inset: 0;
    background-color: var(--backdrop);
    backdrop-filter: blur(4px);
    z-index: var(--z-drawer);
    display: flex;
    justify-content: flex-end;
    animation: fadeIn var(--transition-fast) ease-out;
  }

  .track-info-panel {
    width: 440px;
    max-width: 92vw;
    height: 100%;
    background-color: var(--surface);
    box-shadow: var(--neu-raised-lg);
    border-left: 1px solid var(--divider);
    display: flex;
    flex-direction: column;
    box-sizing: border-box;
    animation: slideInRight var(--transition-normal) cubic-bezier(0.16, 1, 0.3, 1);
    outline: none;
  }

  .drawer-header {
    height: 56px;
    padding: 0 var(--space-4);
    display: flex;
    align-items: center;
    justify-content: space-between;
    border-bottom: 1px solid var(--divider);
    background-color: var(--surface);
    flex-shrink: 0;
  }

  .header-title-box {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--brand-magenta);
  }

  .drawer-title {
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    color: var(--text-primary);
    margin: 0;
  }

  .drawer-loading-state,
  .drawer-error-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    padding: var(--space-6);
    text-align: center;
  }

  .loading-text {
    font-size: var(--fs-sm);
    color: var(--text-secondary);
  }

  .error-text {
    font-size: var(--fs-sm);
    color: var(--status-error);
    margin: 0;
  }

  .drawer-content {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .section-box {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .section-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-secondary);
  }

  /* Portada dropzone */
  .cover-dropzone {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--surface);
    box-shadow: var(--neu-flat);
    border: 1px dashed var(--divider);
    transition: border-color var(--transition-fast) ease;
  }

  .cover-dropzone.is-dragging {
    border-color: var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
  }

  .cover-thumb-frame {
    width: 80px;
    height: 80px;
    border-radius: var(--radius-sm);
    overflow: hidden;
    background-color: var(--surface);
    box-shadow: var(--neu-inset);
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .cover-image {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .cover-placeholder {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-1);
    color: var(--text-tertiary);
  }

  .cover-placeholder-text {
    font-size: var(--fs-xs);
  }

  .cover-details {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .file-picker-label {
    cursor: pointer;
    display: inline-block;
  }

  .neu-picker-trigger {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-3);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    color: var(--text-primary);
    box-shadow: var(--neu-raised);
    transition: transform var(--transition-fast) ease;
  }

  .neu-picker-trigger:hover {
    transform: translateY(-1px);
  }

  .cover-hint {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin: 0;
  }

  .cover-modified-badge {
    font-size: var(--fs-xs);
    color: var(--brand-magenta);
    font-weight: var(--fw-bold);
  }

  /* Formulario de campos */
  .fields-grid {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .form-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .row-two-cols {
    display: flex;
    gap: var(--space-3);
  }

  .col-year {
    width: 90px;
    flex-shrink: 0;
  }

  .col-genre {
    flex: 1;
  }

  .field-label {
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    color: var(--text-secondary);
  }

  .neu-input {
    width: 100%;
    height: 36px;
    box-sizing: border-box;
    padding: 0 var(--space-3);
    font-family: inherit;
    font-size: var(--fs-sm);
    color: var(--text-primary);
    background-color: var(--surface);
    border: none;
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-inset);
    outline: none;
    transition: border-color var(--transition-fast) var(--ease-out);
  }

  .neu-input:focus {
    box-shadow:
      var(--neu-inset),
      0 0 0 2px var(--brand-magenta);
  }

  .neu-select {
    height: 36px;
    padding: 0 var(--space-2);
    font-family: inherit;
    font-size: var(--fs-sm);
    color: var(--text-primary);
    background-color: var(--surface);
    border: none;
    border-radius: var(--radius-sm);
    box-shadow: var(--neu-raised);
    outline: none;
    cursor: pointer;
  }

  /* Links manager */
  .links-manager {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .new-link-row {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .flex-1 {
    flex: 1;
  }

  .field-error-msg {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font-size: var(--fs-xs);
    color: var(--status-error);
    font-weight: var(--fw-bold);
  }

  .links-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  .no-links-text {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
    margin: var(--space-1) 0;
    font-style: italic;
  }

  .link-entry-card {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--surface);
    box-shadow: var(--neu-raised);
    box-sizing: border-box;
  }

  .platform-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
    color: var(--brand-magenta);
    padding: 2px 7px;
    border-radius: var(--radius-xs);
    background-color: var(--brand-magenta-subtle);
    flex-shrink: 0;
  }

  .link-url-text {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-xs);
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .link-actions {
    display: flex;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  /* Checkbox & aviso drive */
  .write-file-section {
    padding-top: var(--space-2);
    border-top: 1px solid var(--divider);
  }

  .checkbox-row {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    cursor: pointer;
    user-select: none;
  }

  .neu-checkbox {
    width: 18px;
    height: 18px;
    accent-color: var(--brand-magenta);
    cursor: pointer;
  }

  .checkbox-label {
    font-size: var(--fs-sm);
    color: var(--text-primary);
    font-weight: var(--fw-medium);
  }

  .drive-sync-warning {
    margin-top: var(--space-2);
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--brand-magenta-subtle);
    color: var(--status-warning);
    font-size: var(--fs-xs);
    line-height: var(--lh-normal);
    border-left: 3px solid var(--status-warning);
  }

  .warning-text {
    flex: 1;
  }

  .save-error-banner {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    background-color: var(--brand-magenta-subtle);
    color: var(--status-error);
    border-radius: var(--radius-sm);
    font-size: var(--fs-xs);
    font-weight: var(--fw-bold);
  }

  /* Pie del drawer */
  .drawer-footer {
    height: 56px;
    padding: 0 var(--space-4);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    border-top: 1px solid var(--divider);
    background-color: var(--surface);
    flex-shrink: 0;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border-width: 0;
  }

  .mono-tabular {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }

  @keyframes fadeIn {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes slideInRight {
    from {
      transform: translateX(100%);
    }
    to {
      transform: translateX(0);
    }
  }

  :global([data-contrast='high']) .track-info-panel {
    border-left: 2px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .cover-dropzone {
    border: 1px solid var(--border-contrast);
  }

  :global([data-contrast='high']) .neu-input {
    border: 1px solid var(--border-contrast);
  }

  /* Tags editor y Textarea */
  .tags-editor {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .tags-chips-list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    min-height: 28px;
    align-items: center;
  }

  .rating-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .rating-readout {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .field-hint-text {
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .roles-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .role-group {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .role-label {
    min-width: 120px;
    font-size: var(--fs-xs);
    color: var(--text-secondary);
  }

  .readonly-chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .readonly-chip {
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    background-color: var(--surface-row-hover);
    border: var(--control-border);
    color: var(--text-primary);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
  }

  :global([data-style='bw']) .readonly-chip {
    background-color: var(--surface);
    border: 1px solid var(--divider);
  }

  .tag-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    background-color: var(--surface-row-active);
    color: var(--brand-magenta-soft);
    border-radius: var(--radius-sm);
    font-size: var(--fs-xs);
    font-weight: var(--fw-medium);
    box-shadow: var(--neu-raised-sm);
  }

  .remove-tag-btn {
    background: none;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 1px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-round);
    margin-left: 2px;
  }

  .remove-tag-btn:hover {
    color: var(--status-danger);
  }

  .no-tags-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }

  .new-tag-row {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }

  .notes-group {
    margin-top: var(--space-3);
  }

  .neu-textarea {
    width: 100%;
    padding: var(--space-2) var(--space-3);
    background-color: var(--surface);
    color: var(--text-primary);
    border: none;
    outline: none;
    border-radius: var(--radius-control);
    box-shadow: var(--neu-inset);
    font-family: var(--font-sans);
    font-size: var(--fs-sm);
    box-sizing: border-box;
    resize: vertical;
    min-height: 70px;
  }

  .neu-textarea:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-contrast='high']) .neu-textarea {
    border: 1px solid var(--border-contrast);
  }

  /* Retro JP: consola lateral de metadatos con bordes nítidos sin sombras blandas */
  :global([data-style='retro-jp']) .track-info-overlay {
    background-color: var(--surface-overlay);
  }

  :global([data-style='retro-jp']) .track-info-panel {
    background-color: var(--surface-elevated);
    border-left: 1.5px solid var(--divider);
    box-shadow: -3px 0 0 0 var(--shadow-hard);
  }

  :global([data-style='retro-jp']) .drawer-header {
    background-color: var(--surface);
    border-bottom: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .drawer-title {
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: var(--fw-regular);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='retro-jp']) .drawer-footer {
    background-color: var(--surface);
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .section-label {
    font-family: var(--font-display);
    font-size: 15px;
    font-weight: var(--fw-regular);
    letter-spacing: 0.06em;
    padding-bottom: var(--space-1);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='retro-jp']) .cover-dropzone {
    background-color: var(--surface);
    border: 1.5px dashed var(--text-secondary);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .cover-thumb-frame {
    box-shadow: none;
    border: 1.5px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
  }

  :global([data-style='retro-jp']) .cover-placeholder {
    color: var(--text-muted);
  }

  :global([data-style='retro-jp']) .neu-picker-trigger {
    border-radius: 999px;
    box-shadow: none;
    border: var(--control-border);
    background-color: var(--surface-elevated);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-picker-trigger:hover {
    transform: none;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='retro-jp']) .neu-input,
  :global([data-style='retro-jp']) .neu-textarea {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  :global([data-style='retro-jp']) .neu-input:focus,
  :global([data-style='retro-jp']) .neu-input:focus-visible,
  :global([data-style='retro-jp']) .neu-textarea:focus,
  :global([data-style='retro-jp']) .neu-textarea:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .neu-select {
    box-shadow: none;
    border: var(--control-border);
    border-color: var(--text-secondary);
    background-color: var(--surface);
    border-radius: 999px;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }

  :global([data-style='retro-jp']) .neu-select:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--brand-magenta);
  }

  :global([data-style='retro-jp']) .tag-chip {
    border-radius: 999px;
    box-shadow: none;
    border: 1px solid var(--brand-magenta);
    background-color: var(--brand-magenta-subtle);
    color: var(--text-accent);
    font-family: var(--font-mono);
  }

  :global([data-style='retro-jp']) .remove-tag-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .link-entry-card {
    box-shadow: none;
    border: var(--border-retro);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
  }

  :global([data-style='retro-jp']) .platform-chip {
    border-radius: 999px;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    padding: 2px 8px;
  }

  :global([data-style='retro-jp']) .write-file-section {
    border-top: 1.5px solid var(--divider);
  }

  :global([data-style='retro-jp']) .neu-checkbox:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='retro-jp']) .drive-sync-warning {
    background-color: var(--surface);
    border: 1.5px solid var(--status-warning);
    border-left-width: 4px;
    border-radius: var(--radius-sm);
    line-height: 1.5;
  }

  :global([data-style='retro-jp']) .error-text,
  :global([data-style='retro-jp']) .field-error-msg {
    color: var(--status-danger);
  }

  :global([data-style='retro-jp']) .save-error-banner {
    background-color: var(--surface);
    color: var(--status-danger);
    border: 1.5px solid var(--status-danger);
    border-radius: var(--radius-sm);
  }

  /* B&W: drawer editorial 0px con borde 1px, chips invertidos y campos wireframe */
  :global([data-style='bw']) .track-info-overlay {
    background-color: var(--surface-overlay);
    backdrop-filter: none;
  }

  :global([data-style='bw']) .track-info-panel {
    background-color: var(--surface-elevated);
    border-left: 1px solid var(--border-contrast);
    border-radius: var(--radius-panel);
    box-shadow: none;
  }

  :global([data-style='bw']) .drawer-header {
    background-color: var(--surface);
    border-bottom: 1px solid var(--divider);
  }

  :global([data-style='bw']) .header-title-box {
    color: var(--text-primary);
  }

  :global([data-style='bw']) .drawer-title {
    font-family: var(--font-display);
    font-size: var(--fs-md);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: -0.02em;
  }

  :global([data-style='bw']) .drawer-footer {
    background-color: var(--surface);
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .section-label {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: var(--fw-bold);
    letter-spacing: 0.08em;
    padding-bottom: var(--space-1);
    border-bottom: 1px solid var(--divider);
    color: var(--text-secondary);
  }

  :global([data-style='bw']) .cover-dropzone {
    background-color: var(--surface);
    border: 1px dashed var(--divider);
    border-radius: var(--radius-panel);
    transition: none;
  }

  :global([data-style='bw']) .cover-dropzone.is-dragging {
    border-style: solid;
    border-color: var(--border-contrast);
    background-color: var(--surface-row-active);
  }

  :global([data-style='bw']) .cover-thumb-frame {
    box-shadow: none;
    border: 1px solid var(--divider);
    border-radius: var(--radius-sm);
    background-color: var(--surface-elevated);
  }

  :global([data-style='bw']) .cover-placeholder {
    color: var(--text-muted);
  }

  :global([data-style='bw']) .neu-picker-trigger {
    border-radius: var(--radius-control);
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface-elevated);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.06em;
    transition: none;
  }

  :global([data-style='bw']) .neu-picker-trigger:hover {
    transform: none;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border-color: var(--surface-contrast);
  }

  :global([data-style='bw']) .cover-modified-badge {
    display: inline-block;
    width: fit-content;
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }

  :global([data-style='bw']) .neu-input,
  :global([data-style='bw']) .neu-textarea {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-sm);
    transition: none;
  }

  :global([data-style='bw']) .neu-input:focus,
  :global([data-style='bw']) .neu-input:focus-visible,
  :global([data-style='bw']) .neu-textarea:focus,
  :global([data-style='bw']) .neu-textarea:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .neu-select {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-control);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }

  :global([data-style='bw']) .neu-select:focus-visible {
    box-shadow: var(--glow-active);
    border-color: var(--border-contrast);
  }

  :global([data-style='bw']) .tag-chip {
    border-radius: var(--radius-sm);
    box-shadow: none;
    border: 1px solid var(--surface-contrast);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    font-weight: var(--fw-bold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  :global([data-style='bw']) .remove-tag-btn {
    color: var(--text-on-contrast);
    border-radius: var(--radius-sm);
  }

  :global([data-style='bw']) .remove-tag-btn:hover {
    background-color: var(--surface);
    color: var(--text-primary);
  }

  :global([data-style='bw']) .remove-tag-btn:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .link-entry-card {
    box-shadow: none;
    border: 1px solid var(--divider);
    background-color: var(--surface);
    border-radius: var(--radius-panel);
  }

  :global([data-style='bw']) .platform-chip {
    border-radius: var(--radius-sm);
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    font-family: var(--font-mono);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 2px 7px;
  }

  :global([data-style='bw']) .write-file-section {
    border-top: 1px solid var(--divider);
  }

  :global([data-style='bw']) .neu-checkbox:focus-visible {
    box-shadow: var(--glow-active);
  }

  :global([data-style='bw']) .drive-sync-warning {
    background-color: var(--surface);
    color: var(--text-primary);
    border: 1px solid var(--border-contrast);
    border-left-width: 3px;
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
    line-height: 1.5;
  }

  :global([data-style='bw']) .error-text,
  :global([data-style='bw']) .field-error-msg {
    color: var(--status-danger);
    font-family: var(--font-mono);
  }

  :global([data-style='bw']) .save-error-banner {
    background-color: var(--surface-contrast);
    color: var(--text-on-contrast);
    border: 1px solid var(--surface-contrast);
    border-radius: var(--radius-sm);
    font-family: var(--font-mono);
  }

  /* WP46: preset de EQ por pista */
  .eq-track-hint {
    font-size: var(--fs-xs);
    color: var(--text-muted);
  }
</style>
