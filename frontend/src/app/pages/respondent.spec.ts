import { TestBed } from '@angular/core/testing';
import {
  ActivatedRoute,
  convertToParamMap,
  provideRouter,
} from '@angular/router';
import { vi } from 'vitest';

import { AssignmentPage } from './assignment.page';
import { MyAssignmentsPage } from './my-assignments.page';
import type {
  MyAssignmentDetail,
  MyAssignmentSummary,
  SurveyMeta,
} from '../core/models';

const survey: SurveyMeta = {
  id: 7,
  title: 'Encuesta abierta',
  description: 'Una encuesta de prueba.',
  status: 'published',
  start_at: '2020-01-01T00:00:00.000Z',
  end_at: '2099-12-31T23:59:59.000Z',
  closed_at: null,
};

const assignment: MyAssignmentSummary = {
  id: 10,
  survey,
  attempt_number: 1,
  status: 'pending',
  can_answer: true,
  assigned_at: '2026-01-01T00:00:00.000Z',
  started_at: null,
  completed_at: null,
  expired_at: null,
};

const detail: MyAssignmentDetail = {
  id: 10,
  survey,
  survey_version_id: 70,
  version_number: 1,
  attempt_number: 1,
  status: 'pending',
  can_answer: true,
  server_time: '2026-01-01T00:00:00.000Z',
  assigned_at: '2026-01-01T00:00:00.000Z',
  started_at: null,
  completed_at: null,
  expired_at: null,
  questions: [
    {
      id: 71,
      position: 1,
      kind: 'single_choice',
      prompt: '¿Acepta?',
      help_text: null,
      is_required: true,
      options: [
        { id: 72, position: 1, label: 'Sí' },
        { id: 73, position: 2, label: 'No' },
      ],
      answer: null,
    },
    {
      id: 74,
      position: 2,
      kind: 'short_text',
      prompt: 'Comentario',
      help_text: 'Opcional',
      is_required: false,
      options: [],
      answer: null,
    },
  ],
};

function jsonResponse(body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json', ...headers },
  });
}

describe('MyAssignmentsPage', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('lists the assignment with a link to answer it', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockImplementation(() =>
        Promise.resolve(jsonResponse([assignment], { 'X-Total-Count': '1' })),
      ),
    );

    await TestBed.configureTestingModule({
      imports: [MyAssignmentsPage],
      providers: [provideRouter([])],
    }).compileComponents();

    const fixture = TestBed.createComponent(MyAssignmentsPage);
    fixture.detectChanges();
    await vi.waitFor(() => expect(fixture.componentInstance.loading()).toBe(false));
    fixture.detectChanges();

    const element = fixture.nativeElement as HTMLElement;
    expect(element.textContent).toContain('Encuesta abierta');
    expect(element.textContent).toContain('Pendiente');
    expect(element.querySelector('a[href="/mis-encuestas/10"]')?.textContent).toContain(
      'Responder',
    );
  });
});

describe('AssignmentPage', () => {
  afterEach(() => vi.unstubAllGlobals());

  async function createPage() {
    const calls: Array<{ url: string; init?: RequestInit }> = [];
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        calls.push({ url, init });
        if (url.endsWith('/submit')) {
          return jsonResponse({
            assignment_id: 10,
            status: 'completed',
            submitted_at: '2026-01-01T01:00:00.000Z',
          });
        }
        if (init?.method === 'PUT') {
          return jsonResponse({
            assignment_id: 10,
            question_id: 71,
            saved_at: '2026-01-01T00:30:00.000Z',
            status: 'in_progress',
          });
        }
        return jsonResponse(detail);
      }),
    );

    await TestBed.configureTestingModule({
      imports: [AssignmentPage],
      providers: [
        provideRouter([]),
        {
          provide: ActivatedRoute,
          useValue: { snapshot: { paramMap: convertToParamMap({ id: '10' }) } },
        },
      ],
    }).compileComponents();

    const fixture = TestBed.createComponent(AssignmentPage);
    fixture.detectChanges();
    await vi.waitFor(() => expect(fixture.componentInstance.loading()).toBe(false));
    fixture.detectChanges();
    return { fixture, component: fixture.componentInstance, calls };
  }

  it('autosaves a choice with the expected payload', async () => {
    const { fixture, component, calls } = await createPage();
    const question = component.data()!.questions[0];

    component.onOptionChange(question, 72, true);
    await vi.waitFor(() =>
      expect(calls.some((call) => call.init?.method === 'PUT')).toBe(true),
    );
    fixture.detectChanges();

    const put = calls.find((call) => call.init?.method === 'PUT')!;
    expect(put.url).toBe('/api/my/assignments/10/answers/71');
    expect(JSON.parse(String(put.init!.body))).toEqual({
      value_text: null,
      option_ids: [72],
    });

    const radio = fixture.nativeElement.querySelector(
      'input[type="radio"][value="72"]',
    ) as HTMLInputElement;
    expect(radio.checked).toBe(true);
  });

  it('submits the attempt and reports success', async () => {
    const { component, calls } = await createPage();

    await component.submit();

    expect(
      calls.some(
        (call) => call.url.endsWith('/submit') && call.init?.method === 'POST',
      ),
    ).toBe(true);
    expect(component.notice()).toContain('enviadas');
  });
});
