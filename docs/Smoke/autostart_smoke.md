# Windows 시작 시 자동 실행 — 스모크 테스트

1. 설치 파일(`AxNox Focus_0.7.1_x64-setup.exe`)로 설치하고 앱을 한 번 켠다.
2. 설정 → 맨 위 "Windows 시작 시 자동 실행" 토글이 켜져 있는지 본다.
3. 작업 관리자 → 시작 앱 탭에 "AxNox Focus"가 "사용"으로 보이는지 확인한다.
4. 토글을 끈다 → 시작 앱 목록에서 사라지는지(또는 "사용 안 함") 확인한다.
5. 다시 켜고 PC를 재부팅한다 → 창 없이 트레이 아이콘만 떠 있는지 확인한다.
6. (경로 갱신) 앱을 다른 폴더에 설치하고 한 번 켠 뒤, 레지스트리
   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`의 "AxNox Focus" 값이 새 exe 경로로 바뀌었는지 확인한다.
