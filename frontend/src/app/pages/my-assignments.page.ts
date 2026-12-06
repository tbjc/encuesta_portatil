import {
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import { ApiError, apiPage } from '../core/api';
import { assignmentStatusLabel, formatDate } from '../core/format';
import type { MyAssignmentSummary } from '../core/models';

@Component({
  selector: 'app-my-assignments',
  imports: [RouterLink],
  templateUrl: './my-assignments.page.html',
})
export class MyAssignmentsPage implements OnInit {
  private readonly router = inject(Router);
  private readonly heading = viewChild<ElementRef<HTMLHeadingElement>>('heading');

  readonly pageSize = 20;
  readonly assignments = signal<MyAssignmentSummary[]>([]);
  readonly total = signal(0);
  readonly offset = signal(0);
  readonly loading = signal(true);
  readonly error = signal<string | null>(null);

  readonly pageNumber = computed(() => Math.floor(this.offset() / this.pageSize) + 1);
  readonly pageCount = computed(() =>
    Math.max(1, Math.ceil(this.total() / this.pageSize)),
  );

  readonly statusLabel = assignmentStatusLabel;
  readonly formatDate = formatDate;

  async ngOnInit(): Promise<void> {
    await this.load();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      const page = await apiPage<MyAssignmentSummary>(
        `/my/assignments?limit=${this.pageSize}&offset=${this.offset()}`,
      );
      this.assignments.set(page.items);
      this.total.set(page.total);
      setTimeout(() => this.heading()?.nativeElement.focus());
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.error.set(
        error instanceof ApiError
          ? error.message
          : 'No se pudieron cargar sus encuestas asignadas.',
      );
    } finally {
      this.loading.set(false);
    }
  }

  async previous(): Promise<void> {
    if (this.offset() === 0) {
      return;
    }
    this.offset.set(Math.max(0, this.offset() - this.pageSize));
    await this.load();
  }

  async next(): Promise<void> {
    if (this.offset() + this.pageSize >= this.total()) {
      return;
    }
    this.offset.set(this.offset() + this.pageSize);
    await this.load();
  }
}
