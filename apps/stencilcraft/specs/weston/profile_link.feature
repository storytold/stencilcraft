Feature: A profile link moves an operation between kinds on the real window
  What a person does: pick an operation holding a photo, choose a profile that runs it another way,
  and answer the question the app asks. On the real window, through the real panels (docs/adr/0004).
  The document is the operator's own: a Cut over one placed image, no strategy chosen yet
  (06-UAT item 17).

  @weston
  Scenario: The Laser · Raster profile links a Cut operation that holds a photo
    Given the app shows "apps/stencilcraft/specs/weston/uat17-operator.stencilcraft"
    When I click the tab "Profiles"
    And I click "New profile"
    And I click "Laser · Raster profile"
    And I click the tab "Operations"
    And I click the operation row "Cut, Pass 1 · Laser (Line) · 1 members · 0% @ 0 mm/min · Profile Cut"
    And I click the tab "Profiles"
    And I click "Laser · Raster profile"
    Then the dialog "Apply Profile Laser · Raster" is on screen
    When I click "Link anyway"
    Then the dialog "Apply Profile Laser · Raster" is not on screen
    And no status names a failure
    And the profile "Laser · Raster" counts 1 linked operation
