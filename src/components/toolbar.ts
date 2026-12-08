import type { CapabilityTag, SortMode, TypeFilter } from '../types';
import { escapeHtml, formatCapLabel } from '../utils';

export interface LibraryFilterState {
  search: string;
  typeFilter: TypeFilter;
  capFilters: Set<CapabilityTag>;
  sortMode: SortMode;
}

interface ToolbarProps {
  filter: LibraryFilterState;
  totalCount: number;
  shownCount: number;
  onSearchChange: (q: string) => void;
  onTypeFilterChange: (tf: TypeFilter) => void;
  onToggleCap: (cap: CapabilityTag) => void;
  onSortChange: (sort: SortMode) => void;
}

const TYPE_PILLS: { id: TypeFilter; label: string }[] = [
  { id: 'all', label: 'All' },
  { id: 'interactive', label: 'Interactive' },
  { id: 'video', label: 'Video' },
  { id: 'web', label: 'Web URL' },
  { id: 'image', label: 'Image & GIF' },
  { id: 'favorites', label: 'Favorites' },
];

const CAP_PILLS: CapabilityTag[] = ['cursor', 'weather', 'location', 'clock'];

export function renderLibraryToolbar(container: HTMLElement, props: ToolbarProps): void {
  const { filter } = props;
  container.innerHTML = `
    <div class="toolbar">
      <div class="toolbar-row">
        <div class="search-box">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
          <input
            type="search"
            class="input"
            id="lib-search"
            placeholder="Search wallpapers by name, author, or capability..."
            value="${escapeHtml(filter.search)}"
            aria-label="Search wallpapers"
          />
        </div>
        <select class="select" id="lib-sort" aria-label="Sort wallpapers">
          <option value="recent" ${filter.sortMode === 'recent' ? 'selected' : ''}>Recently Used</option>
          <option value="newest" ${filter.sortMode === 'newest' ? 'selected' : ''}>Newest Added</option>
          <option value="name_asc" ${filter.sortMode === 'name_asc' ? 'selected' : ''}>Name (A–Z)</option>
          <option value="name_desc" ${filter.sortMode === 'name_desc' ? 'selected' : ''}>Name (Z–A)</option>
          <option value="type" ${filter.sortMode === 'type' ? 'selected' : ''}>Wallpaper Type</option>
        </select>
      </div>
      <div class="toolbar-row" style="justify-content:space-between;">
        <div class="chip-group" role="group" aria-label="Filter by type">
          ${TYPE_PILLS.map(
            (p) => `
            <button type="button" class="chip" data-type-filter="${p.id}" aria-pressed="${
              filter.typeFilter === p.id
            }">${p.label}</button>`
          ).join('')}
        </div>
        <div class="chip-group" role="group" aria-label="Filter by interactive sensors">
          ${CAP_PILLS.map(
            (c) => `
            <button type="button" class="chip" data-cap-filter="${c}" aria-pressed="${filter.capFilters.has(
              c
            )}">${formatCapLabel(c)}</button>`
          ).join('')}
        </div>
      </div>
    </div>
  `;

  const searchInput = container.querySelector<HTMLInputElement>('#lib-search');
  searchInput?.addEventListener('input', () => {
    props.onSearchChange(searchInput.value);
  });

  const sortSelect = container.querySelector<HTMLSelectElement>('#lib-sort');
  sortSelect?.addEventListener('change', () => {
    props.onSortChange(sortSelect.value as SortMode);
  });

  container.querySelectorAll<HTMLButtonElement>('[data-type-filter]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onTypeFilterChange(btn.dataset.typeFilter as TypeFilter);
    });
  });

  container.querySelectorAll<HTMLButtonElement>('[data-cap-filter]').forEach((btn) => {
    btn.addEventListener('click', () => {
      props.onToggleCap(btn.dataset.capFilter as CapabilityTag);
    });
  });
}
